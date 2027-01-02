// Isolated control for the three layout, writer and linker APIs.
// The optional native run also exercises both pipelines requested by AIR.
#include <stddef.h>
#include <llvm-c/Core.h>
#include <llvm-c/BitReader.h>
#include <llvm-c/BitWriter.h>
#include <llvm-c/Linker.h>
#include <llvm-c/Target.h>
#ifdef WITH_PASSES
#include <llvm-c/Transforms/PassBuilder.h>
#endif
#include "fixture.h"

static int layout(LLVMContextRef ctx, LLVMModuleRef m) {
    LLVMSetDataLayout(m, "e-p:64:64-i64:64");
    LLVMTargetDataRef dl = LLVMGetModuleDataLayout(m);
    LLVMTypeRef fields[] = {LLVMIntTypeInContext(ctx, 8), LLVMIntTypeInContext(ctx, 64)};
    for (int packed = 0; packed <= 1; ++packed) {
        LLVMTypeRef pair = LLVMStructTypeInContext(ctx, fields, 2, packed);
        unsigned offset = packed ? 1 : 8;
        if (LLVMOffsetOfElement(dl, pair, 1) != offset ||
            LLVMABISizeOfType(dl, pair) != offset + 8) return 0;
    }
    return 1;
}

int main(void) {
    LLVMContextRef ctx = LLVMContextCreate();
    LLVMModuleRef src = NULL, dst = LLVMModuleCreateWithNameInContext("dst", ctx);
    LLVMModuleRef roundtrip = NULL;
    LLVMMemoryBufferRef buf = LLVMCreateMemoryBufferWithMemoryRange(
        (const char *)valid, sizeof valid, "answer", 0);
    LLVMMemoryBufferRef encoded = NULL;
    int status = 41;
    if (LLVMParseBitcodeInContext2(ctx, buf, &src)) goto done;
    status = 42;
    if (!layout(ctx, src) || !layout(ctx, dst)) goto done;
    status = 43;
    int failed = LLVMLinkModules2(dst, src);
    src = NULL; // LLVMLinkModules2 consumes its source even on failure.
    if (failed || !LLVMGetNamedFunction(dst, "answer")) goto done;
#ifdef WITH_PASSES
    status = 44;
    LLVMSetTarget(dst, "spirv64-unknown-unknown");
    LLVMPassBuilderOptionsRef options = LLVMCreatePassBuilderOptions();
    LLVMErrorRef err = LLVMRunPasses(dst, "always-inline", NULL, options);
    if (!err)
        err = LLVMRunPasses(dst, "function(sroa,mem2reg,loop-unroll,sroa,mem2reg,"
                                 "simplifycfg,lower-switch,structurizecfg)", NULL, options);
    LLVMDisposePassBuilderOptions(options);
    if (err) {
        LLVMDisposeErrorMessage(LLVMGetErrorMessage(err));
        goto done;
    }
#endif
    status = 45;
    encoded = LLVMWriteBitcodeToMemoryBuffer(dst);
    if (!encoded || !LLVMGetBufferSize(encoded) ||
        LLVMParseBitcodeInContext2(ctx, encoded, &roundtrip)) goto done;
    LLVMValueRef fn = LLVMGetNamedFunction(roundtrip, "answer");
    if (!fn) goto done;
    LLVMBasicBlockRef block = LLVMGetFirstBasicBlock(fn);
    if (!block) goto done;
    LLVMValueRef ret = LLVMGetFirstInstruction(block);
    if (!ret || LLVMGetInstructionOpcode(ret) != LLVMRet || LLVMGetNumOperands(ret) != 1)
        goto done;
    LLVMValueRef result = LLVMGetOperand(ret, 0);
    if (LLVMIsAConstantInt(result) && LLVMConstIntGetZExtValue(result) == 42) status = 37;
done:
    if (roundtrip) LLVMDisposeModule(roundtrip);
    if (encoded) LLVMDisposeMemoryBuffer(encoded);
    if (src) LLVMDisposeModule(src);
    LLVMDisposeModule(dst);
    LLVMDisposeMemoryBuffer(buf);
    LLVMContextDispose(ctx);
    return status;
}
