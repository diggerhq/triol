typedef const void *Ref;
extern Ref kTISPropertyInputSourceID, kTISPropertyUnicodeKeyLayoutData;
extern Ref TISCopyCurrentKeyboardInputSource(void), TISCopyCurrentKeyboardLayoutInputSource(void);
extern Ref TISGetInputSourceProperty(Ref, Ref);
extern int EnableSecureEventInput(void), DisableSecureEventInput(void);
extern Ref CFStringCreateWithCString(Ref, const char *, unsigned);
extern unsigned char CFEqual(Ref, Ref);
extern void CFRelease(Ref);
extern int test_refs(Ref);
extern const unsigned char *test_bytes(Ref, long);

static unsigned word(const unsigned char *p) { return p[0] | (p[1] << 8); }
static unsigned offset(const unsigned char *p) { return word(p) | (word(p+2) << 16); }
static unsigned translate(const unsigned char *p, int mods, int key) {
    if (offset(p+12+8)!=40 || offset(p+12+12)!=304) return 0;
    unsigned table = p[48+mods];
    if (table >= 4) return 0;
    unsigned start = offset(p+312+4*table);
    if (start > 1352-256) return 0;
    return word(p+start+2*key);
}
int main(void) {
    if (EnableSecureEventInput()!=-4 || DisableSecureEventInput()!=-4) return 1;
    Ref s = TISCopyCurrentKeyboardInputSource();
    Ref l = TISCopyCurrentKeyboardLayoutInputSource();
    if (!s) return !l && !kTISPropertyInputSourceID && !kTISPropertyUnicodeKeyLayoutData
                     && test_refs(0)==0 ? 41 : 2;
    if (l!=s || test_refs(s)!=3) return 3;
    CFRelease(s);
    if (test_refs(l)!=2) return 4;
    Ref key = CFStringCreateWithCString(0, "TISPropertyInputSourceID", 0x08000100);
    Ref id = TISGetInputSourceProperty(l,key);
    Ref us = CFStringCreateWithCString(0, "com.apple.keylayout.US", 0x08000100);
    if (!id || !CFEqual(id,us) || id!=TISGetInputSourceProperty(l,kTISPropertyInputSourceID)) return 5;
    if (TISGetInputSourceProperty(l,us) || TISGetInputSourceProperty(id,key)
        || TISGetInputSourceProperty(0,key) || TISGetInputSourceProperty(l,0)) return 6;
    Ref layout = TISGetInputSourceProperty(l,kTISPropertyUnicodeKeyLayoutData);
    const unsigned char *p = test_bytes(layout,1352);
    if (!p || word(p)!=0x1002 || word(p+40)!=0x3001 || word(p+304)!=0x4001) return 7;
    if (translate(p,0,0)!='a' || translate(p,2,0)!='A' || translate(p,4,0)!='A'
        || translate(p,6,0)!='a' || translate(p,32,18)!='!' || translate(p,4,18)!='1'
        || translate(p,0,49)!=' ' || translate(p,0,127)!=0xffff) return 8;
    CFRelease(us);
    CFRelease(key);
    CFRelease(l);
    return test_refs(l)==1 && test_refs(id)==1 && test_refs(layout)==1 ? 37 : 9;
}
