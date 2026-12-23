const builtin = @import("builtin");
const std = @import("std");
const fuzz_abi = std.Build.abi.fuzz;

const io: std.Io = std.Io.Threaded.global_single_threaded.io();

pub fn main(init: std.process.Init.Minimal) void {
    @disableInstrumentation();
    var failed: usize = 0;
    for (builtin.test_functions) |test_fn| {
        std.testing.allocator_instance = .init(std.heap.page_allocator, .{});
        std.testing.io_instance = .init(std.testing.allocator, .{
            .argv0 = .init(init.args),
            .environ = init.environ,
        });
        std.testing.environ = init.environ;
        std.debug.print("{s}...", .{test_fn.name});
        if (test_fn.func()) |_| {
            std.debug.print("OK\n", .{});
        } else |err| switch (err) {
            error.SkipZigTest => std.debug.print("SKIP\n", .{}),
            else => {
                failed += 1;
                std.debug.print("FAIL ({t})\n", .{err});
                if (@errorReturnTrace()) |trace| std.debug.dumpErrorReturnTrace(trace);
            },
        }
        std.testing.io_instance.deinit();
        if (std.testing.allocator_instance.deinit() != 0) failed += 1;
    }
    const path = init.environ.getAlloc(std.heap.page_allocator, "DX_SANCOV_PCS") catch |err| switch (err) {
        error.EnvironmentVariableMissing => null,
        else => std.debug.panic("cannot read DX_SANCOV_PCS: {t}", .{err}),
    };
    if (path) |p| writePcs(p) catch |err| std.debug.panic("cannot write {s}: {t}", .{ p, err });
    if (failed != 0) std.process.exit(1);
}

fn writePcs(path: []const u8) !void {
    @disableInstrumentation();
    const file = try std.Io.Dir.cwd().createFile(io, path, .{});
    defer file.close(io);
    var buffer: [4096]u8 = undefined;
    var writer = file.writer(io, &buffer);
    switch (builtin.object_format) {
        .coff => try writeGuardCalls(&writer.interface),
        .elf => try writeCounters(&writer.interface, "__start_", "__stop_"),
        .macho => try writeCounters(&writer.interface, "\x01section$start$__DATA$", "\x01section$end$__DATA$"),
        else => @compileError("no sancov sections for " ++ @tagName(builtin.object_format)),
    }
    try writer.interface.flush();
}

fn writePc(writer: *std.Io.Writer, address: usize, ran: bool) !void {
    @disableInstrumentation();
    try writer.print("0x{x} {d}\n", .{ address, @intFromBool(ran) });
}

fn writeCounters(writer: *std.Io.Writer, comptime prefix: []const u8, comptime suffix: []const u8) !void {
    @disableInstrumentation();
    const counters_start = @extern([*]u8, .{ .name = prefix ++ "__sancov_cntrs" });
    const counters_end = @extern([*]u8, .{ .name = suffix ++ "__sancov_cntrs" });
    const pcs = @extern([*]usize, .{ .name = prefix ++ "__sancov_pcs1" });
    const counters = counters_start[0 .. counters_end - counters_start];
    for (counters, 0..) |count, i| {
        if (pcs[i] == 1) continue;
        try writePc(writer, fuzz_abi.fuzzer_unslide_address(pcs[i]), count != 0);
    }
}

const call_size = switch (builtin.cpu.arch) {
    .aarch64 => 4,
    .x86_64 => 5,
    else => @compileError("no guard call encoding for " ++ @tagName(builtin.cpu.arch)),
};

fn imageBase() [*]const u8 {
    @disableInstrumentation();
    return @extern([*]const u8, .{ .name = "__ImageBase" });
}

fn imageOffset(address: usize) u32 {
    @disableInstrumentation();
    return @truncate(address -% @intFromPtr(imageBase()));
}

fn calledOffset(code: []const u8, offset: i64) ?i64 {
    @disableInstrumentation();
    switch (builtin.cpu.arch) {
        .aarch64 => {
            const word = std.mem.readInt(u32, code[0..4], .little);
            if (word >> 26 != 0b100101) return null;
            return offset + @as(i64, @as(i26, @bitCast(@as(u26, @truncate(word))))) * 4;
        },
        .x86_64 => {
            if (code[0] != 0xe8) return null;
            return offset + call_size + std.mem.readInt(i32, code[1..5], .little);
        },
        else => comptime unreachable,
    }
}

fn writeGuardCalls(writer: *std.Io.Writer) !void {
    @disableInstrumentation();
    const guards_start = @extern([*]const u32, .{ .name = "dx_guards_start" });
    const guards_stop = @extern([*]const u32, .{ .name = "dx_guards_stop" });
    var ran: std.AutoHashMapUnmanaged(u32, void) = .empty;
    defer ran.deinit(std.heap.page_allocator);
    for (guards_start[0 .. guards_stop - guards_start]) |*guard| {
        const offset = @atomicLoad(u32, guard, .monotonic);
        if (offset != 0) try ran.put(std.heap.page_allocator, offset, {});
    }
    const handler = imageOffset(@intFromPtr(&guardRan));
    const image: std.coff.Coff = try .init(imageBase()[0..std.heap.page_size_min], true);
    const alignment = if (builtin.cpu.arch == .aarch64) 4 else 1;
    for (image.getSectionHeaders()) |section| {
        if (!section.isCode()) continue;
        const code = imageBase()[section.virtual_address..][0..section.virtual_size];
        var at: u32 = 0;
        while (at + call_size <= code.len) : (at += alignment) {
            const offset = section.virtual_address + at;
            if (calledOffset(code[at..], offset) != handler) continue;
            try writePc(writer, offset, ran.contains(offset));
        }
    }
}

fn guardRan(guard: *u32) callconv(.c) void {
    @disableInstrumentation();
    @atomicStore(u32, guard, imageOffset(@returnAddress() -% call_size), .monotonic);
}

fn guardsInit(start: [*]u32, stop: [*]u32) callconv(.c) void {
    @disableInstrumentation();
    _ = start;
    _ = stop;
}

comptime {
    if (builtin.object_format == .coff) {
        @export(&guardRan, .{ .name = "__sanitizer_cov_trace_pc_guard" });
        @export(&guardsInit, .{ .name = "__sanitizer_cov_trace_pc_guard_init" });
        asm (
            \\.section .SCOV$GA,"dw"
            \\.p2align 3
            \\.globl __start___sancov_guards
            \\__start___sancov_guards:
            \\.quad 0
            \\.globl dx_guards_start
            \\dx_guards_start:
            \\.section .SCOV$GZ,"dw"
            \\.p2align 3
            \\.globl __stop___sancov_guards
            \\__stop___sancov_guards:
            \\.globl dx_guards_stop
            \\dx_guards_stop:
            \\.quad 0
            \\.section .tls$,"dw"
            \\.p2align 3
            \\.globl __sancov_lowest_stack
            \\__sancov_lowest_stack:
            \\.quad 0
        );
    }
}

export fn runner_test_run(i: u32) void {
    _ = i;
}
export fn runner_test_name(i: u32) fuzz_abi.Slice {
    _ = i;
    return .fromSlice("");
}
export fn runner_broadcast_input(test_i: u32, bytes: fuzz_abi.Slice) void {
    _ = test_i;
    _ = bytes;
}
export fn runner_start_input_poller() void {}
export fn runner_stop_input_poller() void {}
export fn runner_futex_wait(ptr: *const u32, expected: u32) bool {
    _ = ptr;
    _ = expected;
    return false;
}
export fn runner_futex_wake(ptr: *const u32, waiters: u32) void {
    _ = ptr;
    _ = waiters;
}
