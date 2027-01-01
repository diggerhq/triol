"""Original U02 binary-plist vectors, generated from scratch."""
import hashlib
import pathlib
import plistlib
import sys

out = pathlib.Path(sys.argv[1])
uid = plistlib.UID


def write(filename, root):
    data = plistlib.dumps(root, fmt=plistlib.FMT_BINARY)
    (out / filename).write_bytes(data)
    print(hashlib.sha256(data).hexdigest(), filename)


def nib(filename, controller="Delegate", bad=False, connector="NSNibControlConnector"):
    pool = ["$null"]

    def add(obj):
        pool.append(obj)
        return uid(len(pool) - 1)

    def record(cls, **fields):
        metadata = add({"$classname": cls, "$classes": [cls, "NSObject"]})
        return add({"$class": metadata, **fields})

    def array(*values):
        return record("NSArray", **{"NS.objects": list(values)})

    owner = record("NSCustomObject", NSClassName=add("Application"))
    delegate = record("NSCustomObject", NSClassName=add(controller))
    menu = filename == "MainMenu.nib"
    window = (record("NSMenu") if menu else
              record("NSWindowTemplate", NSWindowClass=add("NSWindow")))
    button = record("NSMenuItem" if menu else "NSButton")
    links = array(
        record("NSNibOutletConnector", NSSource=owner, NSDestination=window,
               NSLabel=add("mainMenu" if menu else "window")),
        record(connector, NSSource=button, NSDestination=uid(0) if menu else delegate,
               NSLabel=add("show:")),
        record("NSNibBindingConnector", NSSource=button,
               NSDestination=uid(99999) if bad else delegate,
               NSBinding=add("enabled"), NSKeyPath=add("ready")),
    )
    root = record("NSIBObjectData", NSRoot=owner, NSConnections=links,
                  NSObjectsKeys=array(button, delegate, window),
                  NSObjectsValues=array(window, owner, owner))
    write(filename, {"$version": 100000, "$archiver": "NSKeyedArchiver",
                     "$objects": pool, "$top": {"IB.objectdata": root}})


nib("MainMenu.nib")
nib("Window.nib")
nib("Missing.nib", controller="NotRegistered")
nib("Broken.nib", bad=True)
nib("Unsupported.nib", connector="OtherConnector")
write("Info.plist", {"NSStoryboardDesignatedEntryPointIdentifier": "start",
                     "NSStoryboardIdentifierToNibNameMap": {
                         "start": "Window", "other": "Missing", "escape": "../Window"}})
