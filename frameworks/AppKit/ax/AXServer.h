// Tirol AX server (U11): serves an app's accessibility tree and actions to a
// host harness (E02/E03) as JSON lines, in the shape of qa/reference-gui's
// GuiProbe so the same converter grades a Mac capture and a guest run.
// Original code, Apache-2.0.
#ifndef TIROL_AXSERVER_H
#define TIROL_AXSERVER_H
#import "AXUIElement.h"

// One request per line (flat JSON object, string/integer values, at most
// 1024 bytes); one response per line. Ops (v0):
//   {"op":"hello"}                        -> {"ok":true,"server":"tirol-ax","v":0}
//   {"op":"ax","pid":N}                   -> {"ok":true,"windows":[node...]}
//   {"op":"press","pid":N,"path":"a/b"}   -> {"ok":true} | {"ok":false,"error":...}
//   {"op":"quit"}                         -> {"ok":true}, then returns
// A node is {"role","subrole"?,"identifier"?,"title"?,"description"?,
// "enabled"?,"focused"?,"value"?,"frame":[x,y,w,h],"children"?}: only
// strings and numbers, top-left screen points. A path segment matches a
// child's identifier, or `#i` its index. Walks stop at depth 40 / 5000 nodes.
// Returns 0 after quit or end of input, 1 on an I/O error.
int TirolAXServe(int in_fd, int out_fd);

// Handles one request line; appends the response (with LF) to out/outcap.
// Returns 1 when the request was quit. Exposed for tests.
int TirolAXHandle(const char *line, char **out, size_t *outlen, size_t *outcap);
#endif
