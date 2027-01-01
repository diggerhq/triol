# Interactive Bash in Tirol

The experimental serial demo uses [GNU Bash 3.2 from Darling](../../CREDITS.md#shell-and-command-line-tools). The prompt identifies the guest OS. Bash still supplies command parsing, variables and builtins.

With an existing interactive Bash launch, replace the host-side `tstart` executable with `examples/bash/tstart.sh`. Keep the same image, interpreter, slide and output arguments and pass Bash `--noprofile --norc -i`. Set `TSTART` to the launcher path if it is outside PATH. Omit any existing PS1 entry. Regenerate the launch image before booting the serial guest. The standard `make boot` smoke test does not include this shell or its libraries.

The wrapper passes [one literal environment entry](interactive.env) to the guest. Bash expands `\w` to the current directory, `\$` to the privilege marker and `\040` to a space. At the root directory an ordinary user sees `Tirol [/]$ `. To restore Darling's default, use the original launcher without PS1.

Keep the [upstream credits and licence information](../../CREDITS.md) with demo materials.
