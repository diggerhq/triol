//! Initial argument block (v0), placed at the top of the user stack.
//!
//! At the entry stack pointer, little-endian u64 words:
//! `argc, argv[0..argc], 0, envp[..], 0, apple[..], 0`, followed (higher) by the
//! NUL-terminated strings. The stack pointer is 16-byte aligned and the block ends at
//! or below `top`.
use crate::StartError;
use alloc::string::ToString;
use alloc::vec::Vec;

pub const MAX_ARGS: usize = 256;
pub const MAX_ENV: usize = 256;
pub const MAX_APPLE: usize = 16;
/// Bound on the bytes of all strings together, terminators included.
pub const MAX_STRING_BYTES: usize = 64 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgBlock {
    /// Entry stack pointer; the block occupies `[sp, sp + bytes.len())`.
    pub sp: u64,
    pub bytes: Vec<u8>,
}

fn check(what: &'static str, v: &[&str], max: usize) -> Result<usize, StartError> {
    if v.len() > max {
        return Err(StartError::Args {
            why: "too many strings",
            what,
        });
    }
    let mut n = 0usize;
    for s in v {
        if s.as_bytes().contains(&0) {
            return Err(StartError::Args {
                why: "string contains NUL",
                what,
            });
        }
        n += s.len() + 1;
    }
    Ok(n)
}

pub fn build(
    top: u64,
    args: &[&str],
    env: &[&str],
    apple: &[&str],
) -> Result<ArgBlock, StartError> {
    if args.is_empty() {
        return Err(StartError::Args {
            why: "argc must be at least 1",
            what: "argv",
        });
    }
    let strings = check("argv", args, MAX_ARGS)?
        + check("envp", env, MAX_ENV)?
        + check("apple", apple, MAX_APPLE)?;
    if strings > MAX_STRING_BYTES {
        return Err(StartError::Args {
            why: "strings exceed the size bound",
            what: "block",
        });
    }
    if top % 16 != 0 {
        return Err(StartError::Layout {
            why: "stack top not 16-byte aligned".to_string(),
        });
    }
    let words = 1 + args.len() + 1 + env.len() + 1 + apple.len() + 1;
    let strings_at = top.checked_sub(strings as u64).ok_or(StartError::Layout {
        why: "stack top too low".to_string(),
    })?;
    let sp = strings_at
        .checked_sub(8 * words as u64)
        .ok_or(StartError::Layout {
            why: "stack top too low".to_string(),
        })?
        & !15;
    let mut bytes = alloc::vec![0u8; (top - sp) as usize];
    let mut w = 0usize;
    let mut put = |bytes: &mut Vec<u8>, v: u64| {
        bytes[w..w + 8].copy_from_slice(&v.to_le_bytes());
        w += 8;
    };
    put(&mut bytes, args.len() as u64);
    let mut s = (strings_at - sp) as usize;
    for group in [args, env, apple] {
        for a in group {
            put(&mut bytes, sp + s as u64);
            bytes[s..s + a.len()].copy_from_slice(a.as_bytes());
            s += a.len() + 1; // terminator already zero
        }
        put(&mut bytes, 0);
    }
    Ok(ArgBlock { sp, bytes })
}
