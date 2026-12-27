package common

import (
	"testing"
)

func pomWith(body string) string {
	return `<project xmlns="http://maven.apache.org/POM/4.0.0"><artifactId>app</artifactId>` + body + `</project>`
}

func pomPlugins(body string) string { return "<build><plugins>" + body + "</plugins></build>" }

func pomManaged(body string) string {
	return "<build><pluginManagement><plugins>" + body + "</plugins></pluginManagement></build>"
}

func compilerSettings(body string) string {
	return "<plugin><artifactId>maven-compiler-plugin</artifactId>" + body + "</plugin>"
}

func surefireSettings(body string) string {
	return "<plugin><artifactId>maven-surefire-plugin</artifactId>" + body + "</plugin>"
}

func TestLeftOutByCompiler(t *testing.T) {
	const benchmark = "app/src/test/java/demo/GreetingBenchmark.java"
	const parent = `<parent><artifactId>parent</artifactId></parent>`
	const parentHead = `<project><artifactId>parent</artifactId><properties><left.out>**/*Benchmark*</left.out></properties>`
	excludes := func(attrs, pattern string) string {
		return compilerSettings("<configuration><testExcludes" + attrs + "><testExclude>" + pattern + "</testExclude></testExcludes></configuration>")
	}
	for name, tc := range map[string]struct {
		pom, parent, file string
		want              bool
	}{
		"no pom":                       {file: benchmark},
		"glob":                         {pom: pomPlugins(excludes("", "**/*Benchmark*")), file: benchmark, want: true},
		"path below the source root":   {pom: pomPlugins(excludes("", "demo/GreetingBenchmark.java")), file: benchmark, want: true},
		"folder":                       {pom: pomPlugins(excludes("", "demo/")), file: benchmark, want: true},
		"name without a folder":        {pom: pomPlugins(excludes("", "GreetingBenchmark.java")), file: benchmark},
		"test exclude, main file":      {pom: pomPlugins(excludes("", "**/*Benchmark*")), file: "app/src/main/java/demo/GreetingBenchmark.java"},
		"other language":               {pom: pomPlugins(excludes("", "**/*Benchmark*")), file: "app/src/test/kotlin/demo/GreetingBenchmark.kt"},
		"other module":                 {pom: pomPlugins(excludes("", "**/*Benchmark*")), file: "lib/src/test/java/demo/GreetingBenchmark.java"},
		"main exclude":                 {pom: pomPlugins(compilerSettings("<configuration><excludes><exclude>**/Old.java</exclude></excludes></configuration>")), file: "app/src/main/java/demo/Old.java", want: true},
		"own property":                 {pom: `<properties><skipped>**/*Benchmark*</skipped></properties>` + pomPlugins(excludes("", "${skipped}")), file: benchmark, want: true},
		"unknown property":             {pom: pomPlugins(excludes("", "${skipped}")), file: benchmark},
		"property that uses itself":    {pom: `<properties><skipped>${skipped}</skipped></properties>` + pomPlugins(excludes("", "${skipped}")), file: benchmark},
		"default execution":            {pom: pomPlugins(compilerSettings("<executions><execution><id>default-testCompile</id><configuration><testExcludes><testExclude>**/*Benchmark*</testExclude></testExcludes></configuration></execution></executions>")), file: benchmark, want: true},
		"plugin management":            {pom: pomManaged(excludes("", "**/*Benchmark*")), file: benchmark, want: true},
		"parent":                       {pom: parent, parent: parentHead + pomPlugins(excludes("", "${left.out}")) + "</project>", file: benchmark, want: true},
		"parent of another name":       {pom: parent, parent: "<project><artifactId>other</artifactId>" + pomPlugins(excludes("", "**/*Benchmark*")) + "</project>", file: benchmark},
		"parent from a repository":     {pom: `<parent><artifactId>parent</artifactId><relativePath/></parent>`, parent: parentHead + pomPlugins(excludes("", "${left.out}")) + "</project>", file: benchmark},
		"parent folder":                {pom: `<parent><artifactId>parent</artifactId><relativePath>..</relativePath></parent>`, parent: parentHead + pomPlugins(excludes("", "${left.out}")) + "</project>", file: benchmark, want: true},
		"child replaces the parent":    {pom: parent + pomPlugins(excludes("", "**/Other.java")), parent: parentHead + pomPlugins(excludes("", "${left.out}")) + "</project>", file: benchmark},
		"child adds to the parent":     {pom: parent + pomPlugins(excludes(` combine.children="append"`, "**/Other.java")), parent: parentHead + pomPlugins(excludes("", "${left.out}")) + "</project>", file: benchmark, want: true},
		"plugin that is not passed on": {pom: parent, parent: parentHead + pomPlugins(compilerSettings("<inherited>false</inherited><configuration><testExcludes><testExclude>**/*Benchmark*</testExclude></testExcludes></configuration>")) + "</project>", file: benchmark},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{}
			if tc.pom != "" {
				files["app/pom.xml"] = pomWith(tc.pom)
			}
			if tc.parent != "" {
				files["pom.xml"] = tc.parent
			}
			if got := Excluded(buildCodeRepo(t, files), tc.file); got != tc.want {
				t.Errorf("Excluded(%q) = %v, want %v", tc.file, got, tc.want)
			}
		})
	}
}

func TestLeftOutBySurefire(t *testing.T) {
	excludes := func(pattern string) string {
		return "<configuration><excludes><exclude>" + pattern + "</exclude></excludes></configuration>"
	}
	second := func(body string) string {
		return "<executions><execution><id>slow</id>" + body + "</execution></executions>"
	}
	for name, tc := range map[string]struct {
		plugin string
		want   bool
	}{
		"glob":               {surefireSettings(excludes("**/perf/PerformanceTest.java")), true},
		"class file":         {surefireSettings(excludes("**/PerformanceTest.class")), true},
		"name only":          {surefireSettings(excludes("PerformanceTest")), true},
		"class name":         {surefireSettings(excludes("demo.perf.Performance*")), true},
		"list in one entry":  {surefireSettings(excludes("**/OtherTest.java, **/PerformanceTest.java")), true},
		"other class":        {surefireSettings(excludes("**/OtherTest.java")), false},
		"one method":         {surefireSettings(excludes("**/PerformanceTest#slow")), false},
		"regular expression": {surefireSettings(excludes("%regex[.*OtherTest.*]")), false},
		"second execution runs it": {surefireSettings(excludes("**/PerformanceTest.java") +
			second(`<configuration><excludes combine.self="override"/><includes><include>**/perf/*</include></includes></configuration>`)), false},
		"second execution runs others": {surefireSettings(excludes("**/PerformanceTest.java") +
			second(`<configuration><excludes combine.self="override"/><includes><include>**/other/*</include></includes></configuration>`)), true},
	} {
		t.Run(name, func(t *testing.T) {
			c := buildCodeRepo(t, map[string]string{"pom.xml": pomWith(pomPlugins(tc.plugin))})
			for _, file := range []string{"src/test/java/demo/perf/PerformanceTest.java", "src/test/kotlin/demo/perf/PerformanceTest.kt"} {
				if got := leftOutBySurefire(c, file); got != tc.want {
					t.Errorf("leftOutBySurefire(%q) = %v, want %v", file, got, tc.want)
				}
			}
			if leftOutBySurefire(c, "src/main/java/demo/perf/PerformanceTest.java") {
				t.Error("Surefire leaves out a main file")
			}
		})
	}
}

func TestMavenExcludesUnreadable(t *testing.T) {
	c := buildCodeRepo(t, map[string]string{
		"app/pom.xml": pomWith("<parent><artifactId>parent</artifactId></parent>"),
		"pom.xml":     "<project><artifactId>parent",
	})
	if got := mavenExcludesOf(c, "app"); got.err == nil || got.file != "pom.xml" {
		t.Errorf("mavenExcludesOf() = %q, %v; want an error for the broken parent pom.xml", got.file, got.err)
	}
}
