# SPDX-License-Identifier: Apache-2.0
"""Check the unchanged eight-import hosting executable independently of drawing."""

import subprocess
from concurrent.futures import ThreadPoolExecutor

from link.ui_draw import check as draw


def verify(a, pins, paths, repeat):
    work = a.work

    def boot(slide):
        dest = work / ("client-" + slide)
        cmd = draw.launch_command(a, pins, paths, slide, dest, work / "Client", repeat)
        with dest.with_suffix(".log").open("w") as log:
            subprocess.run(cmd, stdout=log, check=True)
        draw.scanout(dest, a.repeat_kernel)
        serial = (dest / "ramfb.log").read_text()
        if "C05 K EXIT status=0 " not in serial:
            raise ValueError(serial[-500:])
        print("PASS unchanged client", slide, flush=True)

    with ThreadPoolExecutor(2) as pool:
        list(pool.map(boot, ["s1", "s2"]))
