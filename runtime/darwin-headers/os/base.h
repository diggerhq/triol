#pragma once
#include <sys/cdefs.h>
#include <os/availability.h>
#define OS_ASSUME_NONNULL_BEGIN _Pragma("clang assume_nonnull begin")
#define OS_ASSUME_NONNULL_END _Pragma("clang assume_nonnull end")
#define OS_EXPORT extern __attribute__((visibility("default")))
#define OS_NOTHROW __attribute__((nothrow))
#define OS_NONNULL_ALL __attribute__((nonnull))
#define OS_NONNULL(...) __attribute__((nonnull(__VA_ARGS__)))
#define OS_WARN_RESULT __attribute__((warn_unused_result))
#define OS_NORETURN __dead2
#define OS_ALWAYS_INLINE __attribute__((always_inline))
#define OS_UNUSED __unused
#define OS_REFINED_FOR_SWIFT
#define OS_SWIFT_UNAVAILABLE(...)
#define OS_SWIFT_UNAVAILABLE_FROM_ASYNC(...)
#define OS_OPTIONS(name,type,...) typedef type name##_t; enum : type { __VA_ARGS__ }
#define OS_ENUM(name,type,...) typedef enum name : type { __VA_ARGS__ } name##_t
