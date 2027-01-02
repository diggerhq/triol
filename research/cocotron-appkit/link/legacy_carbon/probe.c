// SPDX-License-Identifier: Apache-2.0
// Keep the client imports exactly equal to the five Legacy calls. Like
// WebHTMLView, the process keeps its Create-rule list until exit.
typedef const void *Sources;
extern Sources TISCreateASCIICapableInputSourceList(void);
extern int TSMSetDocumentProperty(void *, unsigned, unsigned, const void *);
extern int TSMRemoveDocumentProperty(void *, unsigned);
extern short UCConvertCFAbsoluteTimeToLongDateTime(double, long long *);
extern const char *GetMacOSStatusCommentString(int);

int main(void)
{
    const unsigned tag = 0x656e6973;
    Sources sources = TISCreateASCIICapableInputSourceList();
    if (!sources || TSMSetDocumentProperty(0, tag, sizeof sources, &sources))
        return 1;
    if (TSMSetDocumentProperty(0, tag, 1, &sources) != -50 ||
        TSMRemoveDocumentProperty(0, tag) || TSMRemoveDocumentProperty(0, tag) != -2528)
        return 2;
    long long time;
    if (UCConvertCFAbsoluteTimeToLongDateTime(-978307200., &time) || time != 2082844800 ||
        UCConvertCFAbsoluteTimeToLongDateTime(0x1p63, &time) != -50)
        return 3;
    const char *known = GetMacOSStatusCommentString(-9814);
    const char *unknown = GetMacOSStatusCommentString(0x7fffffff);
    if (!known || !*known || !unknown || *unknown)
        return 4;
    return 37;
}
