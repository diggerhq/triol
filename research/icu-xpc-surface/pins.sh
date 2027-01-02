N01=afc9315a099e2fa00bd6de44c5afcd51a897a235
LINK=7c17daec460dc9ae0cbcf298e2235418af3d301c
extract() {
    git cat-file -e "$1^{commit}" 2>/dev/null || git fetch -q origin "$1"
    git -C ../.. archive "$1" "$2" | tar xf - -C "$3"
}
