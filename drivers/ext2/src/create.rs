//! Direct-block creation and replacement on the probe's exclusive, trusted image.
use super::*;

fn put16(b: &mut [u8], off: usize, value: u16) {
    b[off..off + 2].copy_from_slice(&value.to_le_bytes());
}
fn put32(b: &mut [u8], off: usize, value: u32) {
    b[off..off + 4].copy_from_slice(&value.to_le_bytes());
}
fn write(d: &mut impl BlockIo, n: u32, b: &Block) -> Result<()> {
    d.write(u64::from(n) * SECTORS, b).map_err(Error::Device)
}

// Check the one group's counters against the bitmap before reserving anything.
fn validate_map(map: &Block, count: u32, start: u32, free: u32, group_free: u16) -> Result<()> {
    if free != u32::from(group_free)
        || (0..start).any(|i| !allocated(map, i))
        || (start..count).filter(|&i| !allocated(map, i)).count() != free as usize
    {
        return Err(Error::Layout);
    }
    Ok(())
}

fn reserve(map: &mut Block, count: u32, start: u32) -> Result<u32> {
    let bit = (start..count)
        .find(|&i| !allocated(map, i))
        .ok_or(Error::Full)?;
    map[bit as usize / 8] |= 1 << (bit % 8);
    Ok(bit)
}

// The full directory was validated by lookup. Split slack after a live entry.
fn insert(dir: &mut Block, name: &[u8], ino: u32) -> Result<()> {
    let mut entry = &mut dir[..];
    while !entry.is_empty() {
        if entry.len() < 8 {
            return Err(Error::Directory);
        }
        let span = half(entry, 4) as usize;
        let keep = (8 + entry[6] as usize).next_multiple_of(4);
        if span < keep || span > entry.len() || span & 3 != 0 {
            return Err(Error::Directory);
        }
        if word(entry, 0) != 0 && span - keep >= 8 + name.len() {
            put16(entry, 4, keep as u16);
            let new = &mut entry[keep..span];
            new.fill(0);
            put32(new, 0, ino);
            put16(new, 4, new.len() as u16);
            new[6] = name.len() as u8;
            new[7] = 1;
            new[8..8 + name.len()].copy_from_slice(name);
            return Ok(());
        }
        entry = &mut entry[span..];
    }
    Err(Error::Full)
}

/// Create a new root file, mode 0600 and UID/GID 0, with caller-supplied
/// Unix seconds. Requires exclusive access and ordered, durable flushes.
/// Discard or check the image offline after any device error.
pub fn create_file(d: &mut impl BlockIo, name: &[u8], bytes: &[u8], now: u32) -> Result<()> {
    store(d, name, bytes, now, true)
}

/// Replace an existing root file, including truncation to zero. Same
/// exclusive access, flush and error recovery requirements as create_file.
pub fn replace_file(d: &mut impl BlockIo, name: &[u8], bytes: &[u8], now: u32) -> Result<()> {
    store(d, name, bytes, now, false)
}

fn store(d: &mut impl BlockIo, name: &[u8], bytes: &[u8], now: u32, create: bool) -> Result<()> {
    if d.read_only() {
        return Err(Error::ReadOnly);
    }
    if bytes.len() > MAX_FILE {
        return Err(Error::Length);
    }
    if name.len() > 255 || name == b"." || name == b".." {
        return Err(Error::Directory);
    }
    let mut layout = Layout::load(d)?;
    let existing = match layout.lookup(d, name) {
        Ok(_) if create => return Err(Error::Exists),
        Ok(file) => Some(file),
        Err(Error::Missing) if create => None,
        Err(e) => return Err(e),
    };
    let mut header = [0; BS];
    let mut group = [0; BS];
    let mut dir = [0; BS];
    read(d, 0, &mut header)?;
    read(d, 1, &mut group)?;

    let sb = &header[1024..];
    if word(sb, 84) != 11 {
        return Err(Error::Layout);
    }
    let mut nb = word(sb, 12);
    let mut ni = word(sb, 16);
    validate_map(
        &layout.used,
        layout.blocks,
        layout.data,
        nb,
        half(&group, 12),
    )?;
    validate_map(&layout.live, layout.inodes, 10, ni, half(&group, 14))?;
    let (index, old, directory) = if let Some((ino, ptr, _)) = existing {
        (ino - 1, ptr, None)
    } else {
        let root = layout.root(d)?;
        read(d, root, &mut dir)?;
        let index = reserve(&mut layout.live, layout.inodes, 10)?;
        insert(&mut dir, name, index + 1)?;
        ni -= 1;
        (index, [0; DIRECT], Some(root))
    };
    // Plan the entire change in memory. A full volume must fail before
    // writing the dirty marker or modifying any existing file data.
    let count = bytes.len().div_ceil(BS);
    let mut blocks = old;
    for (index, block) in blocks.iter_mut().enumerate() {
        if index < count && *block == 0 {
            *block = reserve(&mut layout.used, layout.blocks, layout.data)?;
            nb -= 1;
        } else if index >= count && *block != 0 {
            layout.used[*block as usize / 8] &= !(1 << (*block % 8));
            nb += 1;
            *block = 0;
        }
    }
    put16(&mut group, 12, nb as u16);
    put16(&mut group, 14, ni as u16);
    let table = 4 + index / 16;
    let mut nodes = [0; BS];
    read(d, table, &mut nodes)?;
    let pos = (index % 16) as usize * 256;
    let inode = &mut nodes[pos..pos + 256];
    if create {
        inode.fill(0);
        put16(inode, 0, 0x8180);
        put16(inode, 26, 1);
        put32(inode, 8, now);
    }
    put32(inode, 4, bytes.len() as u32);
    put32(inode, 12, now);
    put32(inode, 16, now);
    put32(inode, 28, (count as u32) * SECTORS as u32);
    for (index, block) in blocks.iter().enumerate() {
        put32(inode, 40 + 4 * index, *block);
    }

    // Flush the dirty marker before changing data. Publish clean only
    // after flushing all new data and allocation metadata.
    put16(&mut header, 1024 + 58, 0);
    write(d, 0, &header)?;
    d.flush().map_err(Error::Device)?;
    for (chunk, block) in bytes.chunks(BS).zip(blocks) {
        let mut data = [0; BS];
        data[..chunk.len()].copy_from_slice(chunk);
        write(d, block, &data)?;
    }
    write(d, table, &nodes)?;
    if blocks != old {
        write(d, 2, &layout.used)?;
    }
    if create || blocks != old {
        write(d, 1, &group)?;
    }
    if let Some(root) = directory {
        write(d, 3, &layout.live)?;
        write(d, root, &dir)?;
    }
    d.flush().map_err(Error::Device)?;
    put32(&mut header, 1024 + 12, nb);
    put32(&mut header, 1024 + 16, ni);
    put32(&mut header, 1024 + 48, now);
    put16(&mut header, 1024 + 58, 1);
    write(d, 0, &header)?;
    d.flush().map_err(Error::Device)
}
