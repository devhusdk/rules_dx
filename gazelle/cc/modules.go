package cc

import (
	_ "embed"
	"encoding/json"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

//go:embed module_headers.json
var moduleHeadersJSON []byte

var moduleHeaders = sync.OnceValue(func() map[string]string {
	headers := make(map[string]string)
	if err := json.Unmarshal(moduleHeadersJSON, &headers); err != nil {
		panic("cc: module_headers.json: " + err.Error())
	}
	return headers
})

// Why: the index leaves out headers that several modules have, headers behind an include path and generated ones, and for some libraries names a target that has only the headers.
var libraryHeaders = map[string][]string{
	"@assimp//:assimp":                   {"assimp/"},
	"@boringssl//:crypto":                {"openssl/"},
	"@boringssl//:ssl":                   {"openssl/dtls1.h", "openssl/ssl.h", "openssl/ssl3.h", "openssl/tls1.h"},
	"@brotli//:brotlidec":                {"brotli/decode.h"},
	"@brotli//:brotlienc":                {"brotli/encode.h"},
	"@cairo//:cairo":                     {"cairo-ft.h", "cairo-pdf.h", "cairo-ps.h", "cairo-svg.h", "cairo.h", "cairo/"},
	"@capnp-cpp//src/kj/compat:kj-tls":   {"kj/compat/tls.h"},
	"@cjson//:cjson":                     {"cjson/cJSON.h"},
	"@cpptrace//:cpptrace":               {"cpptrace/", "ctrace/"},
	"@ffmpeg//:avcodec":                  {"libavcodec/"},
	"@ffmpeg//:avdevice":                 {"libavdevice/"},
	"@ffmpeg//:avfilter":                 {"libavfilter/"},
	"@ffmpeg//:avformat":                 {"libavformat/"},
	"@ffmpeg//:avutil":                   {"libavutil/"},
	"@ffmpeg//:swresample":               {"libswresample/"},
	"@ffmpeg//:swscale":                  {"libswscale/"},
	"@flatbuffers//:flatbuffers":         {"flatbuffers/"},
	"@gflags//:gflags":                   {"gflags/"},
	"@glfw//:glfw":                       {"GLFW/"},
	"@google_benchmark//:benchmark":      {"benchmark/"},
	"@gperftools//:cpu_profiler":         {"gperftools/profiler.h"},
	"@gperftools//:tcmalloc":             {"gperftools/"},
	"@grpc//:grpc":                       {"grpc/"},
	"@grpc//:grpc++":                     {"grpc++/", "grpcpp/"},
	"@grpc//:grpc++_reflection":          {"grpcpp/ext/proto_server_reflection_plugin.h"},
	"@harfbuzz//:harfbuzz":               {"harfbuzz/", "hb-ft.h", "hb-ot.h", "hb.h"},
	"@hiredis//:hiredis":                 {"hiredis/"},
	"@imgui//:imgui":                     {"imgui.h"},
	"@jemalloc//:jemalloc":               {"jemalloc/"},
	"@libarchive//libarchive:libarchive": {"archive.h", "archive_entry.h"},
	"@libexpat//:libexpat":               {"expat.h"},
	"@libgit2//:libgit2":                 {"git2.h", "git2/"},
	"@libjpeg_turbo//:jpeg":              {"jerror.h", "jpeglib.h"},
	"@libjpeg_turbo//:turbojpeg":         {"turbojpeg.h"},
	"@libssh2//:libssh2":                 {"libssh2.h", "libssh2_publickey.h", "libssh2_sftp.h"},
	"@libtiff//:libtiff":                 {"tiff.h", "tiffio.h", "tiffio.hxx"},
	"@libusb//:libusb":                   {"libusb-1.0/", "libusb.h"},
	"@libxml2//:libxml2":                 {"libxml/", "libxml2/"},
	"@libzmq//:libzmq":                   {"zmq.h", "zmq_utils.h"},
	"@mimalloc//:mimalloc":               {"mimalloc-new-delete.h", "mimalloc-override.h", "mimalloc.h"},
	"@mosquitto//:libmosquitto":          {"mosquitto.h", "mosquitto/", "mosquittopp.h"},
	"@ncurses//:ncurses":                 {"curses.h", "ncurses.h", "ncurses/"},
	"@nghttp2//:nghttp2":                 {"nghttp2/"},
	"@nlohmann_json//:json":              {"nlohmann/"},
	"@onetbb//:onetbb":                   {"oneapi/tbb.h", "oneapi/tbb/", "tbb/"},
	"@opencv//:calib":                    {"opencv2/calib.hpp", "opencv2/calib/"},
	"@opencv//:core":                     {"opencv2/core.hpp", "opencv2/core/"},
	"@opencv//:dnn":                      {"opencv2/dnn.hpp", "opencv2/dnn/"},
	"@opencv//:features":                 {"opencv2/features.hpp", "opencv2/features/"},
	"@opencv//:flann":                    {"opencv2/flann.hpp", "opencv2/flann/"},
	"@opencv//:highgui":                  {"opencv2/highgui.hpp", "opencv2/highgui/"},
	"@opencv//:imgcodecs":                {"opencv2/imgcodecs.hpp", "opencv2/imgcodecs/"},
	"@opencv//:imgproc":                  {"opencv2/imgproc.hpp", "opencv2/imgproc/"},
	"@opencv//:objdetect":                {"opencv2/objdetect.hpp", "opencv2/objdetect/"},
	"@opencv//:photo":                    {"opencv2/photo.hpp", "opencv2/photo/"},
	"@opencv//:stitching":                {"opencv2/stitching.hpp", "opencv2/stitching/"},
	"@openssl//:crypto":                  {"openssl/"},
	"@openssl//:ssl":                     {"openssl/dtls1.h", "openssl/ssl.h", "openssl/ssl2.h", "openssl/ssl3.h", "openssl/tls1.h"},
	"@opus//:opus":                       {"opus.h", "opus/"},
	"@pcre2//:pcre2":                     {"pcre2.h"},
	"@poco//:PocoFoundation":             {"Poco/"},
	"@poco//:PocoNet":                    {"Poco/Net/"},
	"@portaudio//:portaudio":             {"portaudio.h"},
	"@postgres//:libpq":                  {"libpq-fe.h", "postgresql/libpq-fe.h"},
	"@prometheus-cpp//core:core":         {"prometheus/"},
	"@prometheus-cpp//pull:pull":         {"prometheus/exposer.h"},
	"@prometheus-cpp//push:push":         {"prometheus/gateway.h"},
	"@protobuf//:differencer":            {"google/protobuf/util/message_differencer.h"},
	"@protobuf//:json_util":              {"google/protobuf/util/json_util.h"},
	"@protobuf//:protobuf":               {"google/protobuf/"},
	"@protobuf//:protoc_lib":             {"google/protobuf/compiler/"},
	"@protobuf//:time_util":              {"google/protobuf/util/time_util.h"},
	"@rapidyaml//:rapidyaml":             {"c4/yml/", "ryml.hpp", "ryml_std.hpp"},
	"@sdl2//:sdl2":                       {"SDL.h", "SDL2/"},
	"@sdl3//:sdl3":                       {"SDL3/"},
	"@sfml//:audio":                      {"SFML/Audio.hpp", "SFML/Audio/"},
	"@sfml//:graphics":                   {"SFML/Graphics.hpp", "SFML/Graphics/"},
	"@sfml//:network":                    {"SFML/Network.hpp", "SFML/Network/"},
	"@sfml//:system":                     {"SFML/System.hpp", "SFML/System/"},
	"@sfml//:window":                     {"SFML/Window.hpp", "SFML/Window/"},
	"@simdjson//:simdjson":               {"simdjson.h"},
	"@xxhash//:xxhash":                   {"xxhash.h"},
	"@zlib//:zlib":                       {"zconf.h", "zlib.h"},
}

// Why: generated Cap'n Proto code compiles against the copy rules_dx pins, so a second copy in the same binary would break it.
var capnprotoHeaders = map[string][]string{
	"capnp":     {"capnp/"},
	"capnp_rpc": {"capnp/ez-rpc.h", "capnp/rpc-twoparty.capnp.h", "capnp/rpc-twoparty.h", "capnp/rpc.capnp.h", "capnp/rpc.h"},
	"json":      {"capnp/compat/json.capnp.h", "capnp/compat/json.h"},
	"kj":        {"kj/"},
	"kj_async":  {"kj/async-io.h", "kj/async-queue.h", "kj/async-unix.h", "kj/async-win32.h", "kj/async.h", "kj/timer.h"},
	"kj_gzip":   {"kj/compat/gzip.h"},
	"kj_http":   {"kj/compat/http.h", "kj/compat/url.h"},
	"kj_test":   {"kj/compat/gtest.h", "kj/test.h"},
}

var headerCapnproto = sync.OnceValue(func() map[string][]string { return byHeader(capnprotoHeaders) })

var stockSchemaHeaders = []string{"capnp/c++.capnp.h", "capnp/compat/json.capnp.h", "capnp/rpc-twoparty.capnp.h", "capnp/rpc.capnp.h", "capnp/schema.capnp.h", "capnp/stream.capnp.h"}

func capnprotoTarget(include string) (string, bool) {
	if include == "kj/compat/tls.h" || strings.HasSuffix(include, ".capnp.h") && !slices.Contains(stockSchemaHeaders, include) {
		return "", false
	}
	targets := closest(headerCapnproto(), include)
	if len(targets) == 0 {
		return "", false
	}
	return targets[0], true
}

func closest(libraries map[string][]string, include string) []string {
	for name := include; name != ""; name = name[:strings.LastIndex(strings.TrimSuffix(name, "/"), "/")+1] {
		if found := libraries[name]; len(found) > 0 {
			return found
		}
	}
	return nil
}

var mainHeaders = map[string][]string{
	"@catch2//:catch2_main":    {"catch2/"},
	"@googletest//:gtest_main": {"gmock/", "gtest/"},
}

var headerLibraries = sync.OnceValue(func() map[string][]string { return byHeader(libraryHeaders) })

var headerMains = sync.OnceValue(func() map[string][]string { return byHeader(mainHeaders) })

func byHeader(headers map[string][]string) map[string][]string {
	libraries := make(map[string][]string)
	for library, names := range headers {
		for _, name := range names {
			libraries[name] = append(libraries[name], library)
		}
	}
	for _, names := range libraries {
		slices.Sort(names)
	}
	return libraries
}

func declaredLibrary(c *config.Config, library string) (string, bool) {
	lbl, err := label.Parse(library)
	if err != nil || c.ModuleToApparentName == nil {
		return "", false
	}
	repo := c.ModuleToApparentName(lbl.Repo)
	if repo == "" {
		return "", false
	}
	return common.ModuleLabel(c, lbl.Repo, lbl.Pkg, lbl.Name).String(), true
}

func declaredProvider(c *config.Config, libraries map[string][]string, include string) (string, bool) {
	for name := include; name != ""; name = name[:strings.LastIndex(strings.TrimSuffix(name, "/"), "/")+1] {
		for _, library := range libraries[name] {
			if declared, ok := declaredLibrary(c, library); ok {
				return declared, true
			}
		}
	}
	return "", false
}

func moduleLibrary(c *config.Config, include string) (string, bool) {
	if c == nil || c.ModuleToApparentName == nil {
		return "", false
	}
	if library, ok := declaredProvider(c, headerLibraries(), include); ok {
		return library, true
	}
	return declaredLibrary(c, moduleHeaders()[include])
}

func modulesProviding(include string) []string {
	var libraries []string
	for name := include; name != "" && len(libraries) == 0; name = name[:strings.LastIndex(strings.TrimSuffix(name, "/"), "/")+1] {
		libraries = slices.Concat(headerLibraries()[name], headerMains()[name])
	}
	if exact, ok := moduleHeaders()[include]; ok && len(libraries) == 0 {
		libraries = []string{exact}
	}
	var modules []string
	for _, library := range libraries {
		if lbl, err := label.Parse(library); err == nil && !slices.Contains(modules, lbl.Repo) {
			modules = append(modules, lbl.Repo)
		}
	}
	return modules
}
