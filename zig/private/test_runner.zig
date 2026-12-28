const builtin = @import("builtin");
const std = @import("std");
const fuzz_abi = std.Build.abi.fuzz;

const testing = std.testing;

const io: std.Io = std.Io.Threaded.global_single_threaded.io();

pub const std_options: std.Options = .{ .logFn = log };

var logged_errors: usize = 0;
var fuzz_tests: usize = 0;

fn report(comptime format: []const u8, args: anytype) void {
    @disableInstrumentation();
    var buffer: [256]u8 = undefined;
    var stderr = std.Io.File.stderr().writerStreaming(io, &buffer);
    stderr.interface.print(format, args) catch return;
    stderr.interface.flush() catch return;
}

pub fn log(
    comptime level: std.log.Level,
    comptime scope: @EnumLiteral(),
    comptime format: []const u8,
    args: anytype,
) void {
    @disableInstrumentation();
    if (level == .err) logged_errors +|= 1;
    if (@backingInt(level) <= @backingInt(testing.log_level)) {
        report("[" ++ @tagName(scope) ++ "] (" ++ @tagName(level) ++ "): " ++ format ++ "\n", args);
    }
}

pub fn fuzz(
    context: anytype,
    comptime testOne: fn (context: @TypeOf(context), *testing.Smith) anyerror!void,
    options: testing.FuzzInputOptions,
) anyerror!void {
    @disableInstrumentation();
    fuzz_tests += 1;
    for (options.corpus) |input| {
        var smith: testing.Smith = .{ .in = input };
        try testOne(context, &smith);
    }
    var empty: testing.Smith = .{ .in = "" };
    try testOne(context, &empty);
}

fn parseArgs(args: std.process.Args) void {
    @disableInstrumentation();
    var arena: std.heap.ArenaAllocator = .init(std.heap.page_allocator);
    defer arena.deinit();
    const list = args.toSlice(arena.allocator()) catch |err| std.debug.panic("cannot read the arguments: {t}", .{err});
    for (list[1..]) |arg| {
        const seed = std.mem.cutPrefix(u8, arg, "--seed=") orelse std.debug.panic("unrecognized command line argument: {s}", .{arg});
        testing.random_seed = std.fmt.parseUnsigned(u32, seed, 0) catch |err| std.debug.panic("{s}: {t}", .{ arg, err });
    }
}

fn environment(init: std.process.Init.Minimal, name: []const u8) ?[]const u8 {
    @disableInstrumentation();
    return init.environ.getAlloc(std.heap.page_allocator, name) catch |err| switch (err) {
        error.EnvironmentVariableMissing => null,
        else => std.debug.panic("cannot read {s}: {t}", .{ name, err }),
    };
}

fn createPrematureExitFile(path: []const u8) void {
    @disableInstrumentation();
    const file = std.Io.Dir.cwd().createFile(io, path, .{}) catch |err| {
        report("cannot create {s}: {t}\n", .{ path, err });
        return;
    };
    file.close(io);
}

pub fn main(init: std.process.Init.Minimal) void {
    @disableInstrumentation();
    const tests = builtin.test_functions;
    if (tests.len == 0) {
        report("{s} contains no tests. Add one, or remove the target.\n", .{environment(init, "TEST_TARGET") orelse "This target"});
        std.process.exit(1);
    }
    parseArgs(init.args);
    const premature_exit_file = environment(init, "TEST_PREMATURE_EXIT_FILE");
    if (premature_exit_file) |path| createPrematureExitFile(path);
    var passed: usize = 0;
    var skipped: usize = 0;
    var failed: usize = 0;
    var leaked: usize = 0;
    for (tests, 1..) |test_fn, number| {
        testing.allocator_instance = .init(std.heap.page_allocator, .{
            .canary = 0xc3a701ba,
            .check_write_after_free = true,
        });
        testing.io_instance = .init(testing.allocator, .{
            .argv0 = .init(init.args),
            .environ = init.environ,
        });
        testing.environ = init.environ;
        testing.log_level = .warn;
        report("{d}/{d} {s}...", .{ number, tests.len, test_fn.name });
        if (test_fn.func()) |_| {
            passed += 1;
            report("OK\n", .{});
        } else |err| switch (err) {
            error.SkipZigTest => {
                skipped += 1;
                report("SKIP\n", .{});
            },
            else => {
                failed += 1;
                report("FAIL ({t})\n", .{err});
                if (@errorReturnTrace()) |trace| std.debug.dumpErrorReturnTrace(trace);
            },
        }
        testing.io_instance.deinit();
        if (testing.allocator_instance.deinit() != 0) leaked += 1;
    }
    if (passed == tests.len) {
        report("All {d} tests passed.\n", .{passed});
    } else {
        report("{d} passed; {d} skipped; {d} failed.\n", .{ passed, skipped, failed });
    }
    if (logged_errors != 0) report("{d} errors were logged.\n", .{logged_errors});
    if (leaked != 0) report("{d} tests leaked memory.\n", .{leaked});
    if (fuzz_tests != 0) report("{d} fuzz tests found.\n", .{fuzz_tests});
    if (counts_coverage) {
        if (environment(init, "DX_SANCOV_PCS")) |path| {
            writePcs(path) catch |err| std.debug.panic("cannot write {s}: {t}", .{ path, err });
        }
    }
    if (premature_exit_file) |path| {
        std.Io.Dir.cwd().deleteFile(io, path) catch |err| report("cannot delete {s}: {t}\n", .{ path, err });
    }
    if (failed != 0 or leaked != 0 or logged_errors != 0) std.process.exit(1);
}

const counts_coverage = switch (builtin.object_format) {
    .coff => switch (builtin.cpu.arch) {
        .aarch64, .x86_64 => true,
        else => false,
    },
    else => builtin.fuzz,
};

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
    if (counts_coverage and builtin.object_format == .coff) {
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

const TlsDirectory = extern struct {
    start: *const usize,
    end: *const usize,
    index: *const u32,
    callbacks: *const usize,
    zero_fill: u32 = 0,
    characteristics: u32 = 0,
};

const single_threaded_tls = struct {
    var index: u32 = 0;
    var start: usize linksection(".tls") = 0;
    var end: usize linksection(".tls$ZZZ") = 0;
    const no_callbacks: usize = 0;
    const directory: TlsDirectory = .{
        .start = &start,
        .end = &end,
        .index = &index,
        .callbacks = &no_callbacks,
    };
};

comptime {
    if (counts_coverage and builtin.object_format == .coff and builtin.single_threaded and !builtin.link_libc) {
        @export(&single_threaded_tls.index, .{ .name = "_tls_index" });
        @export(&single_threaded_tls.start, .{ .name = "_tls_start" });
        @export(&single_threaded_tls.end, .{ .name = "_tls_end" });
        @export(&single_threaded_tls.directory, .{ .name = "_tls_used" });
    }
}

comptime {
    if (builtin.fuzz) {
        @export(&runner_test_run, .{ .name = "runner_test_run" });
        @export(&runner_test_name, .{ .name = "runner_test_name" });
        @export(&runner_broadcast_input, .{ .name = "runner_broadcast_input" });
        @export(&runner_start_input_poller, .{ .name = "runner_start_input_poller" });
        @export(&runner_stop_input_poller, .{ .name = "runner_stop_input_poller" });
        @export(&runner_futex_wait, .{ .name = "runner_futex_wait" });
        @export(&runner_futex_wake, .{ .name = "runner_futex_wake" });
    }
}

fn runner_test_run(i: u32) callconv(.c) void {
    _ = i;
}
fn runner_test_name(i: u32) callconv(.c) fuzz_abi.Slice {
    _ = i;
    return .fromSlice("");
}
fn runner_broadcast_input(test_i: u32, bytes: fuzz_abi.Slice) callconv(.c) void {
    _ = test_i;
    _ = bytes;
}
fn runner_start_input_poller() callconv(.c) void {}
fn runner_stop_input_poller() callconv(.c) void {}
fn runner_futex_wait(ptr: *const u32, expected: u32) callconv(.c) bool {
    _ = ptr;
    _ = expected;
    return false;
}
fn runner_futex_wake(ptr: *const u32, waiters: u32) callconv(.c) void {
    _ = ptr;
    _ = waiters;
}
