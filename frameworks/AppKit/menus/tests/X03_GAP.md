# Missing interface: app-published menus in the Tirol shell (for the coordinator)

X03 (`desktop/shell/src/apps.rs`, PR #199) hard-codes `MENUS` for every app;
its comment defers app menus to "X02's menu protocol", which does not exist.
So U06 has nothing real to publish to.

Smallest failing example: Tally's main menu has an Edit menu with Undo (Cmd-Z)
and a Format menu. On X03 the bar still shows FILE/EDIT with UNDO trapping
`menu_undo`, and Format never appears. Expected: the bar shows exactly the
`MB0` snapshot the app published (`tests/expected.txt`, first block).

Proposal: adopt `MB0` (README) as the v0 app-to-shell menu record, carried on
the X02 client connection; owner X03 (or an X03 child) for the shell side.
