# Process-local file references for the CarbonCore host probe

Run after [icons.py --files](icons.md) with the same pinned checkout and tools.

    python3 -IB link/local_ref.py SRC ICONS_OUTPUT FRESH_DIRECTORY

The probe first runs native temporary-directory tests, including replacement,
symlink following, altered keys and eviction. It then rebuilds the original
ARM64 CarbonCore from four objects. Adding only local_ref.o must preserve all
12 exports and remove exactly _sys_name_to_handle and _sys_handle_to_name
from the 81 unresolved imports. Both images remain diagnostic. The new
object belongs inside CarbonCore, with the original export list.

The helper uses only absolute paths shorter than 4096 bytes. The most recent
path and symlink policy for each device/inode pair are recorded under a
mutex. Inserting a 33rd distinct identity evicts the oldest insertion.
A lookup checks the complete 80-byte key, snapshots the path, then checks
device and inode again. No server or Linux handle translation is involved.

References have no cross-process or persistence guarantee. They cannot
track renames, distinguish inode reuse or prevent changes after lookup.
They confer no authority to access a file. Native tests exercise the helper
on the build host. No ARM64 file operation or guest launch is tested.
