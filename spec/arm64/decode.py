"""Minimal A64 decoder for the instructions that appear at a Darwin call site.

Written for A02 from the A64 encoding tables in the Arm ARM (DDI 0487),
independently of any Apple or LLVM source. It covers only MOVZ/MOVN (64-bit),
SVC, B.cond, BL and RET; anything else is rejected rather than guessed.
"""

COND = ["eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc",
        "hi", "ls", "ge", "lt", "gt", "le", "al", "nv"]


class DecodeError(ValueError):
    pass


def _sext(value, bits):
    sign = 1 << (bits - 1)
    return (value ^ sign) - sign


def decode(word):
    if not isinstance(word, int) or not 0 <= word <= 0xFFFFFFFF:
        raise DecodeError("not a 32-bit word: %r" % (word,))
    # Move wide immediate, 64-bit: sf=1, opc, 100101, hw, imm16, Rd
    if (word >> 23) & 0x1FF in (0b100100101, 0b110100101):
        opc = (word >> 29) & 0x3
        hw = (word >> 21) & 0x3
        imm = (word >> 5) & 0xFFFF
        rd = word & 0x1F
        if opc == 0b10:
            return {"op": "movz", "rd": rd, "imm": imm << (16 * hw)} if hw else {"op": "movz", "rd": rd, "imm": imm}
        if opc == 0b00:
            value = ~(imm << (16 * hw))
            out = {"op": "movn", "rd": rd, "imm": imm, "value": value}
            if hw:
                out["hw"] = hw
            return out
    # SVC: 11010100 000 imm16 000 01
    if word & 0xFFE0001F == 0xD4000001:
        return {"op": "svc", "imm": (word >> 5) & 0xFFFF}
    # B.cond: 0101010 0 imm19 0 cond
    if word & 0xFF000010 == 0x54000000:
        return {"op": "b.cond", "cond": COND[word & 0xF],
                "offset": _sext((word >> 5) & 0x7FFFF, 19) * 4}
    # BL: 1 00101 imm26
    if word & 0xFC000000 == 0x94000000:
        return {"op": "bl", "offset": _sext(word & 0x3FFFFFF, 26) * 4}
    # RET Rn: 1101011 0010 11111 000000 Rn 00000
    if word & 0xFFFFFC1F == 0xD65F0000:
        return {"op": "ret", "rn": (word >> 5) & 0x1F}
    raise DecodeError("unsupported encoding %08x" % word)
