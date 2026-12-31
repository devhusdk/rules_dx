#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_import::{AttributeValue, Imported, Request};
    use dx_lock::Scratch;
    use dx_os_sys_core::fs::link_dir;
    use dx_test_scratch::{tempdir, write_file};
    use java_import::{Gradle, Maven, Sbt, Tools, import, run_process};
    use mvn_version as _;
    use serde as _;
    use serde_json as _;
    use std::env;
    use std::fs;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::path::Path;
    use std::process::Command;
    use std::thread;

    const CENTRAL: [(&str, &str); 5] = [
        (
            "com/example/base/7/base-7.pom",
            "<groupId>com.example</groupId><artifactId>base</artifactId><version>7</version><packaging>pom</packaging>
            <properties><tool>3.1</tool></properties>
            <dependencyManagement><dependencies>
            <dependency><groupId>com.example</groupId><artifactId>tool</artifactId><version>${tool}</version></dependency>
            </dependencies></dependencyManagement>",
        ),
        (
            "org/bom/all/2/all-2.pom",
            "<groupId>org.bom</groupId><artifactId>all</artifactId><version>2</version><packaging>pom</packaging>
            <dependencyManagement><dependencies>
            <dependency><groupId>org.bom</groupId><artifactId>part</artifactId><version>2.5</version></dependency>
            </dependencies></dependencyManagement>",
        ),
        (
            "org/bom/part/2.5/part-2.5.pom",
            "<groupId>org.bom</groupId><artifactId>part</artifactId><version>2.5</version>",
        ),
        (
            "org/multi/kit/1/kit-1.pom",
            "<!-- do_not_remove: published-with-gradle-metadata -->
            <groupId>org.multi</groupId><artifactId>kit</artifactId><version>1</version>",
        ),
        (
            "org/multi/kit-jvm/1/kit-jvm-1.pom",
            "<groupId>org.multi</groupId><artifactId>kit-jvm</artifactId><version>1</version>",
        ),
    ];

    const KIT_MODULE: &str = r#"{
        "formatVersion": "1.1",
        "component": {"group": "org.multi", "module": "kit", "version": "1"},
        "variants": [
            {
                "name": "jvmApiElements-published",
                "attributes": {"org.gradle.category": "library", "org.gradle.usage": "java-api"},
                "available-at": {"url": "../../kit-jvm/1/kit-jvm-1.module", "group": "org.multi", "module": "kit-jvm", "version": "1"}
            },
            {
                "name": "jvmRuntimeElements-published",
                "attributes": {"org.gradle.category": "library", "org.gradle.usage": "java-runtime"},
                "available-at": {"url": "../../kit-jvm/1/kit-jvm-1.module", "group": "org.multi", "module": "kit-jvm", "version": "1"}
            }
        ]
    }"#;

    fn file_url(path: &Path) -> String {
        let text = path.display().to_string().replace('\\', "/");
        format!("file:///{}", text.trim_start_matches('/'))
    }

    fn project(body: &str) -> String {
        format!("<project>\n<modelVersion>4.0.0</modelVersion>\n{body}\n</project>\n")
    }

    fn library(coordinates: &str, more: &str) -> String {
        let mut parts = coordinates.split(':');
        let mut next = || parts.next().unwrap_or_default();
        let (group, artifact, version) = (next(), next(), next());
        let version = if version.is_empty() {
            String::new()
        } else {
            format!("<version>{version}</version>")
        };
        format!(
            "<dependency><groupId>{group}</groupId><artifactId>{artifact}</artifactId>{version}{more}</dependency>\n"
        )
    }

    fn module(name: &str, body: &str) -> String {
        project(&format!(
            "<parent><groupId>org.app</groupId><artifactId>root</artifactId><version>1</version></parent>\n<artifactId>{name}</artifactId>\n{body}"
        ))
    }

    fn run(files: &[(&str, String)]) -> Result<Imported, String> {
        run_mirroring("*", files)
    }

    fn run_mirroring(mirrored: &str, files: &[(&str, String)]) -> Result<Imported, String> {
        let dir = tempdir("java-import-");
        let home = dir.path().join("home");
        write_file(
            &home,
            ".gradle/gradle.properties",
            &format!("central={}\n", file_url(&dir.path().join("central"))),
        );
        for (path, body) in CENTRAL {
            write_file(&dir.path().join("central"), path, &project(body));
        }
        write_file(
            &dir.path().join("central"),
            "org/multi/kit/1/kit-1.module",
            KIT_MODULE,
        );
        write_file(
            &home,
            ".m2/settings.xml",
            &format!(
                "<settings><mirrors><mirror><id>all</id><mirrorOf>{mirrored}</mirrorOf><url>{}</url></mirror></mirrors></settings>",
                file_url(&dir.path().join("central"))
            ),
        );
        write_file(&home, ".sbt/repositories", "[repositories]\n");
        let root = dir.path().join("work");
        for (path, text) in files {
            write_file(&root, path, text);
        }
        write_file(
            dir.path(),
            "default.properties",
            &format!(
                "distributionUrl={}\n",
                file_url(&dx_testing::env_file("DX_GRADLE")).replacen(':', "\\:", 1)
            ),
        );
        let java = dx_testing::env_file("DX_MAVEN_JAVA");
        let tools = Tools {
            gradle: Gradle {
                home: Some(home.join(".gradle")),
                java: java.clone(),
                wrapper_jar: dx_testing::env_file("DX_GRADLE_WRAPPER"),
                wrapper_properties: dir.path().join("default.properties"),
            },
            maven: Maven {
                home: Some(home.clone()),
                jar: dx_testing::env_file("DX_MAVEN_PROJECTS"),
                java: java.clone(),
            },
            sbt: Sbt {
                home: Some(home.join(".sbt")),
                java,
                launcher: dx_testing::env_file("DX_SBT"),
            },
        };
        let request = Request {
            files: files
                .iter()
                .map(|(path, _)| (*path).to_owned())
                .filter(|path| {
                    [
                        "pom.xml",
                        "build.gradle",
                        "build.gradle.kts",
                        "build.sbt",
                        "libs.versions.toml",
                    ]
                    .iter()
                    .any(|name| Path::new(path).ends_with(name))
                })
                .collect(),
            root,
        };
        let result = import(&tools, &request);
        assert!(!request.root.join("target").exists());
        result
            .map(|mut imported| {
                imported.unmoved.sort();
                imported
            })
            .map_err(|error| error.to_string())
    }

    fn bundles(imported: &Imported) -> &str {
        imported
            .manifest
            .split_once("[bundles]\n")
            .expect("bundles")
            .1
    }

    fn unmoved(imported: &Imported) -> Vec<String> {
        imported.unmoved.iter().map(ToString::to_string).collect()
    }

    fn subjects(imported: &Imported) -> Vec<String> {
        unmoved(imported)
            .iter()
            .map(|note| {
                note.split_once("; ")
                    .map_or(note.as_str(), |(head, _)| head)
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn parents_modules_and_boms_become_one_catalog() {
        let root = project(&format!(
            "<parent><groupId>com.example</groupId><artifactId>base</artifactId><version>7</version></parent>
            <groupId>org.app</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging>
            <modules><module>api</module><module>web</module></modules>
            <properties><kit>1.10</kit></properties>
            <dependencyManagement><dependencies>\n{}{}{}</dependencies></dependencyManagement>",
            library("org.bom:all:2", "<type>pom</type><scope>import</scope>"),
            library("org.kit:kit-core:${kit}", ""),
            library("org.kit:kit-extra:${kit}", ""),
        ));
        let api = module(
            "api",
            &format!(
                "<dependencies>\n{}{}{}{}</dependencies>",
                library("org.kit:kit-core", ""),
                library("org.kit:kit-extra", ""),
                library("com.example:tool", ""),
                library("org.bom:part", "<scope>test</scope>"),
            ),
        );
        let web = module(
            "web",
            &format!(
                "<dependencies>\n{}{}{}{}</dependencies>",
                library("org.app:api:1", ""),
                library(
                    "net.one:client:4",
                    "<exclusions><exclusion><groupId>log</groupId><artifactId>log</artifactId></exclusion></exclusions>"
                ),
                library("net.two:client:5", "<classifier>linux</classifier>"),
                library(
                    "net.two:client:5",
                    "<type>test-jar</type><scope>test</scope>"
                ),
            ),
        );
        let imported = run(&[
            ("pom.xml", root),
            ("api/pom.xml", api),
            ("web/pom.xml", web),
        ])
        .expect("import");
        assert_eq!(
            imported.manifest,
            r#"excluded_artifacts = ["org.app:api"]

[versions]
client = "5"
kit = "1.10"

[libraries]
all = { module = "org.bom:all", version = "2", is_bom = "true" }
base = { module = "com.example:base", version = "7", is_bom = "true" }
client = { module = "net.one:client", version = "4", exclusions = "['log:log']" }
client-linux = { module = "net.two:client", version.ref = "client", classifier = "linux" }
client-tests = { module = "net.two:client", version.ref = "client", classifier = "tests" }
kit-core = { module = "org.kit:kit-core", version.ref = "kit" }
kit-extra = { module = "org.kit:kit-extra", version.ref = "kit" }
part = { module = "org.bom:part", version = "2.5" }
tool = { module = "com.example:tool", version = "3.1" }

[bundles]
runtime-api = ["kit-core", "kit-extra", "tool"]
runtime-web = ["client", "client-linux", "kit-core", "kit-extra", "tool"]
testRuntime-api = ["part"]
testRuntime-web = ["client-tests"]
"#
        );
        assert_eq!(unmoved(&imported), Vec::<String>::new());
    }

    #[test]
    fn a_test_that_reads_the_source_tree_is_named() {
        let root = project(
            "<groupId>org.app</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging>
            <modules><module>app</module></modules>",
        );
        let app = module("app", "");
        let reads = "class A {\n    Path base = Path.of(\"src/main/resources\");\n}\n".to_owned();
        let classpath = "class B {\n    String name = \"messages.properties\";\n}\n".to_owned();
        let imported = run(&[
            ("pom.xml", root),
            ("app/pom.xml", app),
            ("app/src/test/java/org/app/A.java", reads.clone()),
            ("app/src/test/java/org/app/B.java", classpath),
            ("app/src/main/java/org/app/Main.java", reads),
        ])
        .expect("import");
        assert_eq!(
            subjects(&imported),
            [
                "app/src/test/java/org/app/A.java:2: reads the source tree by relative path, which a test cannot see"
            ]
        );
    }

    #[test]
    fn maven_scopes_decide_the_runtime_bundles() {
        let root = "<groupId>org.app</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging>
            <modules><module>api</module><module>spi</module><module>web</module></modules>";
        let api = module(
            "api",
            &format!(
                "<dependencies>\n{}{}{}</dependencies>",
                library("a:compiled:1", ""),
                library("a:driver:1", "<scope>runtime</scope>"),
                library("a:servlet:1", "<scope>provided</scope>"),
            ),
        );
        let spi = module(
            "spi",
            &format!("<dependencies>\n{}</dependencies>", library("a:spi:1", "")),
        );
        let web = module(
            "web",
            &format!(
                "<dependencies>\n{}{}{}</dependencies>",
                library("org.app:api:1", ""),
                library("org.app:spi:1", "<scope>provided</scope>"),
                library("a:assert:1", "<scope>test</scope>"),
            ),
        );
        let imported = run(&[
            ("pom.xml", project(root)),
            ("api/pom.xml", api),
            ("spi/pom.xml", spi),
            ("web/pom.xml", web),
        ])
        .expect("import");
        let (_libraries, bundles) = imported
            .manifest
            .split_once("[bundles]\n")
            .expect("bundles");
        assert_eq!(
            bundles,
            r#"runtime-api = ["compiled", "driver"]
runtime-spi = ["spi"]
runtime-web = ["compiled", "driver"]
testRuntime-api = ["servlet"]
testRuntime-web = ["assert", "spi"]
"#
        );
    }

    #[test]
    fn a_gradle_build_becomes_one_catalog() {
        let imported = run(&[
            (
                "settings.gradle",
                "rootProject.name = 'app'\ninclude 'api', 'web'\n".to_owned(),
            ),
            (
                "build.gradle",
                "subprojects {
    apply plugin: 'java-library'
    group = 'org.app'
    repositories {
        maven { url = uri(central) }
        maven { url = uri('https://me:secret@repo.example/m2') }
    }
    configurations.all { exclude group: 'log', module: 'log' }
}
"
                .to_owned(),
            ),
            (
                "api/build.gradle.kts",
                "configurations.create(\"generator\")
dependencies {
    \"api\"(platform(\"org.bom:all:2\"))
    \"api\"(\"org.bom:part\")
    \"implementation\"(\"a:lib:1.9\")
    \"generator\"(\"a:generator:1\")
}
"
                .to_owned(),
            ),
            (
                "web/build.gradle",
                "dependencies {
    implementation project(':api')
    implementation 'org.app:api:1'
    implementation 'org.multi:kit:1'
    implementation('a:lib:1.10') { exclude group: 'b', module: 'c' }
    testImplementation 'a:lib:1.10:tests'
    runtimeOnly files('../lib/old.jar')
    compileOnly gradleApi()
}
"
                .to_owned(),
            ),
            ("lib/old.jar", String::new()),
            (
                "buildSrc/build.gradle",
                "plugins { id 'java-gradle-plugin' }\n".to_owned(),
            ),
            ("samples/build.gradle", String::new()),
        ])
        .expect("import");
        assert_eq!(
            imported.manifest,
            r#"[versions]
lib = "1.10"

[libraries]
all = { module = "org.bom:all", version = "2", is_bom = "true" }
kit-jvm = { module = "org.multi:kit-jvm", version = "1" }
lib = { module = "a:lib", version.ref = "lib" }
lib-tests = { module = "a:lib", version.ref = "lib", classifier = "tests" }
part = { module = "org.bom:part", version = "2.5" }

[bundles]
runtime-api = ["lib", "part"]
runtime-web = ["kit-jvm", "lib", "part"]
testRuntime-web = ["lib-tests"]
"#
        );
        assert_eq!(
            imported.repositories,
            [
                "https://maven-central.storage-download.googleapis.com/maven2/",
                "https://repo1.maven.org/maven2/",
                "https://repo.example/m2",
            ]
        );
        assert_eq!(
            subjects(&imported),
            [
                "api/build.gradle.kts: a:lib 1.9 becomes 1.10",
                "api/build.gradle.kts: every library excludes log:log",
                "api/build.gradle.kts: libraries of build tools: a:generator",
                "buildSrc/build.gradle: it builds plugins for Gradle or sbt, so it was not imported",
                "samples/build.gradle: no other project lists this one, so it was not imported",
                "web/build.gradle: lib/old.jar is a jar on disk",
                "web/build.gradle: only this use of a:lib excludes b:c",
            ]
        );
    }

    #[test]
    fn a_catalog_a_gradle_build_already_has_gains_what_it_lacks() {
        let build = "plugins { id 'java-library' }
repositories { maven { url = uri(central) } }
dependencies {
    implementation platform(libs.all)
    implementation 'org.bom:part'
    implementation 'a:lib:1.10'
}
";
        let catalog = "# kept
[libraries]
all = { group = \"org.bom\", name = \"all\", version = \"2\" }
lib = \"org.other:lib:3\"
";
        let imported = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            ("build.gradle", build.to_owned()),
            ("gradle/libs.versions.toml", catalog.to_owned()),
        ])
        .expect("import");
        assert_eq!(
            imported.manifest,
            "# kept
[libraries]
a-lib = { module = \"a:lib\", version = \"1.10\" }
all = { group = \"org.bom\", name = \"all\", version = \"2\", is_bom = \"true\" }
lib = \"org.other:lib:3\"
part = { module = \"org.bom:part\", version = \"2.5\" }

[bundles]
runtime = [\"a-lib\", \"part\"]
"
        );
    }

    #[test]
    fn the_jars_of_gradle_are_left_out_when_the_temporary_folder_is_a_link() {
        if env::var_os("DX_TEMPORARY_FOLDER_IS_LINKED").is_some() {
            let imported = run(&[
                ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
                (
                    "build.gradle",
                    "apply plugin: 'java-library'\ndependencies { compileOnly gradleApi() }\n"
                        .to_owned(),
                ),
            ])
            .expect("import");
            assert_eq!(unmoved(&imported), Vec::<String>::new());
            return;
        }
        let dir = tempdir("java-import-link-");
        let real = dir.path().join("real");
        let link = dir.path().join("link");
        fs::create_dir_all(&real).expect("temporary folder");
        link_dir(&real, &link).expect("link");
        let own = env::current_exe().expect("test binary");
        let run = Scratch::run(
            Command::new(own)
                .args([
                    "--exact",
                    "tests::the_jars_of_gradle_are_left_out_when_the_temporary_folder_is_a_link",
                ])
                .env("DX_TEMPORARY_FOLDER_IS_LINKED", "1")
                .env("TMPDIR", &link)
                .env("TMP", &link)
                .env("TEMP", &link),
            Duration::from_secs(240),
        );
        let log = String::from_utf8(run.expect("import")).expect("text");
        assert!(log.contains("1 passed"), "{log}");
    }

    #[test]
    fn kotlin_compiler_plugins_and_opt_ins_are_named() {
        let build = "configurations { kotlinCompilerPluginClasspathMain }
dependencies {
    kotlinCompilerPluginClasspathMain 'org.jetbrains.kotlin:kotlin-scripting-compiler-embeddable:2.2.0'
    kotlinCompilerPluginClasspathMain 'org.jetbrains.kotlin:kotlin-serialization-compiler-plugin-embeddable:2.2.0'
    kotlinCompilerPluginClasspathMain 'org.jetbrains.kotlin:kotlin-compose-compiler-plugin-embeddable:2.2.0'
}
class Options {
    Object jvmTarget
    Object optIn
}
class NativeOptions {
    Object optIn
}
class Compile extends DefaultTask {
    @Internal
    Options compilerOptions = new Options()
}
tasks.register('compileKotlin', Compile) {
    compilerOptions.optIn = providers.provider { ['kotlin.ExperimentalStdlibApi', 'org.lib.Unstable'] }
}
class NativeCompile extends DefaultTask {
    @Internal
    NativeOptions compilerOptions = new NativeOptions()
}
tasks.register('compileKotlinNative', NativeCompile) {
    compilerOptions.optIn = providers.provider { ['kotlin.native.OnlyNative'] }
}
";
        let imported = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            ("build.gradle", build.to_owned()),
        ])
        .expect("import");
        assert_eq!(
            subjects(&imported),
            [
                "build.gradle: Kotlin compiler plugins: kotlin-serialization-compiler-plugin",
                "build.gradle: Kotlin opt-ins: org.lib.Unstable",
            ]
        );
        assert_eq!(
            imported.bazelrc,
            ["common --@rules_dx//kotlin:kotlinc_opts=//gradle/kotlinc:options"]
        );
        assert_eq!(
            imported
                .extra
                .get("kotlinc/BUILD.bazel")
                .map(String::as_str),
            Some(
                r#"load("@rules_dx//kotlin:defs.bzl", "kotlinc_options")

kotlinc_options(
    name = "options",
    visibility = ["//visibility:public"],
    x_jsr_305 = "strict",
    x_optin = [
        "kotlin.ExperimentalStdlibApi",
    ],
)
"#
            )
        );
    }

    #[test]
    fn maven_annotation_processor_paths_become_processor_bundles() {
        let root = project(
            "<groupId>org.app</groupId><artifactId>app</artifactId><version>1</version>
            <build><plugins><plugin><artifactId>maven-compiler-plugin</artifactId><configuration><annotationProcessorPaths><path>
            <groupId>org.mapstruct</groupId><artifactId>mapstruct-processor</artifactId><version>1.6.3</version>
            </path></annotationProcessorPaths></configuration></plugin></plugins></build>",
        );
        let imported = run(&[("pom.xml", root)]).expect("import");
        assert_eq!(unmoved(&imported), Vec::<String>::new());
        assert_eq!(
            bundles(&imported),
            "annotationProcessor = [\"mapstruct-processor\"]\ntestAnnotationProcessor = [\"mapstruct-processor\"]\n"
        );
    }

    #[test]
    fn maven_processors_on_the_classpath_become_processor_bundles() {
        let dependencies = "<dependencies>
            <dependency><groupId>org.projectlombok</groupId><artifactId>lombok</artifactId><version>1.18.40</version><scope>provided</scope></dependency>
            <dependency><groupId>org.immutables</groupId><artifactId>value</artifactId><version>2.10.1</version><scope>test</scope></dependency>
            </dependencies>";
        let module = "<groupId>org.app</groupId><artifactId>app</artifactId><version>1</version>";
        let found =
            run(&[("pom.xml", project(&format!("{module}{dependencies}")))]).expect("import");
        assert_eq!(
            bundles(&found),
            "annotationProcessor = [\"lombok\"]\ntestAnnotationProcessor = [\"lombok\", \"value\"]\ntestRuntime = [\"lombok\", \"value\"]\n"
        );
        let off = format!(
            "{module}<properties><maven.compiler.proc>none</maven.compiler.proc></properties>{dependencies}"
        );
        let skipped = run(&[("pom.xml", project(&off))]).expect("import");
        assert!(!bundles(&skipped).contains("nnotationProcessor"));
    }

    #[test]
    fn annotation_processor_configurations_become_processor_bundles() {
        let build = "plugins { id 'java' }
dependencies {
    annotationProcessor 'org.projectlombok:lombok:1.18.30'
    testAnnotationProcessor 'com.google.dagger:dagger-compiler:2.51'
}
";
        let imported = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            ("build.gradle", build.to_owned()),
        ])
        .expect("import");
        assert_eq!(unmoved(&imported), Vec::<String>::new());
        assert_eq!(
            bundles(&imported),
            "annotationProcessor = [\"lombok\"]\ntestAnnotationProcessor = [\"dagger-compiler\"]\n"
        );
    }

    #[test]
    fn processors_no_target_runs_are_reported() {
        let build = "plugins { id 'java' }
configurations { ksp; kspTest }
dependencies {
    annotationProcessor project(':beans')
    ksp 'com.squareup.moshi:moshi-kotlin-codegen:1.15.2'
    kspTest project(':codegen')
}
";
        let imported = run(&[
            (
                "settings.gradle",
                "rootProject.name = 'app'\ninclude 'beans', 'codegen'\n".to_owned(),
            ),
            ("build.gradle", build.to_owned()),
            ("beans/build.gradle", "plugins { id 'java' }\n".to_owned()),
            ("codegen/build.gradle", "plugins { id 'java' }\n".to_owned()),
        ])
        .expect("import");
        assert_eq!(
            subjects(&imported),
            [
                "build.gradle: annotation processors no target runs: :beans, :codegen, com.squareup.moshi:moshi-kotlin-codegen"
            ]
        );
    }

    fn settings(imported: &Imported) -> Vec<String> {
        imported
            .attributes
            .iter()
            .flat_map(|(folder, wanted)| {
                wanted.iter().map(move |attribute| {
                    let value = match &attribute.value {
                        AttributeValue::Names(names) => names.join(" "),
                        AttributeValue::Dict(entries) => format!("{entries:?}"),
                        AttributeValue::Flag(flag) => flag.to_string(),
                        AttributeValue::Text(text) => text.clone(),
                    };
                    format!("{folder}: {} = {value}", attribute.name)
                })
            })
            .collect()
    }

    #[test]
    fn gradle_compiler_and_test_settings_move_to_the_targets() {
        let build = "plugins { id 'java' }
tasks.withType(JavaCompile).configureEach {
    options.compilerArgs.addAll(['-parameters', '-Aapp.model=spring', '--add-exports', 'jdk.compiler/com.sun.tools.javac.api=ALL-UNNAMED', '-Xplugin:Own'])
}
test {
    jvmArgs '-Xshare:off'
    maxHeapSize = '1g'
    systemProperty 'app.mode', 'test'
    systemProperty 'app.home', projectDir.path
    environment 'APP_ZONE', 'north'
    environment 'APP_TOKEN', 'abc'
}
";
        let imported = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            ("build.gradle", build.to_owned()),
        ])
        .expect("import");
        assert_eq!(
            settings(&imported),
            [
                ": javacopts = -Aapp.model=spring --add-exports=jdk.compiler/com.sun.tools.javac.api=ALL-UNNAMED",
                ": jvm_flags = -Xshare:off -Xmx1g -Dapp.mode=test",
                ": env = {\"APP_ZONE\": \"north\"}",
            ]
        );
        assert_eq!(
            subjects(&imported),
            [
                "build.gradle: compiler options: -Xplugin:Own",
                "build.gradle: test JVM settings: system property app.home, environment variable APP_TOKEN",
            ]
        );
    }

    #[test]
    fn android_modules_get_resources_and_apk_targets() {
        let classes = "class Defaults { String applicationId; Integer minSdk; Integer targetSdk; Integer versionCode; String versionName }
class Variant { String name; boolean minifyEnabled }
class Android { String namespace; Defaults defaultConfig; List<Variant> buildTypes = []; List<Variant> productFlavors = [] }
";
        let app = format!(
            "plugins {{ id 'java-library' }}
{classes}extensions.add('android', new Android(namespace: 'com.example.app', defaultConfig: new Defaults(applicationId: 'com.example.app', minSdk: 24, targetSdk: 34, versionCode: 3, versionName: '1.2'), buildTypes: [new Variant(name: 'debug'), new Variant(name: 'release', minifyEnabled: true), new Variant(name: 'staging')], productFlavors: [new Variant(name: 'full'), new Variant(name: 'demo')]))
dependencies {{
    implementation project(':lib')
    implementation 'com.google.android.material:material:1.12.0'
    testImplementation 'junit:junit:4.13.2'
}}
"
        );
        let lib = format!(
            "plugins {{ id 'java-library' }}
{classes}extensions.add('android', new Android(namespace: 'com.example.lib', defaultConfig: new Defaults()))
"
        );
        let imported = run(&[
            (
                "settings.gradle",
                "rootProject.name = 'shop'\ninclude 'app', 'lib'\n".to_owned(),
            ),
            ("app/build.gradle", app),
            ("app/src/main/AndroidManifest.xml", "<manifest/>".to_owned()),
            (
                "app/src/main/res/values/strings.xml",
                "<resources/>".to_owned(),
            ),
            ("app/src/main/assets/fonts/a.txt", "a".to_owned()),
            (
                "app/src/debug/AndroidManifest.xml",
                "<manifest/>".to_owned(),
            ),
            ("app/src/main/java/a/Main.java", "package a;".to_owned()),
            ("app/src/main/kotlin/b/Screen.kt", "package b".to_owned()),
            ("app/src/test/java/a/MainTest.java", "package a;".to_owned()),
            ("lib/build.gradle", lib),
            ("lib/src/main/assets/b.txt", "b".to_owned()),
            (
                "lib/src/main/res/values/strings.xml",
                "<resources/>".to_owned(),
            ),
        ])
        .expect("import");
        assert_eq!(
            imported.files.keys().collect::<Vec<_>>(),
            [
                "app/BUILD.bazel",
                "lib/BUILD.bazel",
                "lib/src/main/AndroidManifest.xml"
            ]
        );
        assert_eq!(
            imported.files["app/BUILD.bazel"],
            r#"load("@rules_dx//android:defs.bzl", "android_apk", "android_resources")

android_resources(
    name = "resources",
    custom_package = "com.example.app",
    manifest = "src/main/AndroidManifest.xml",
    resource_files = glob(["src/main/res/**"]),
    visibility = ["//visibility:public"],
    deps = [
        "//lib:resources",
        "@maven//:com_google_android_material_material",
    ],
)

android_apk(
    name = "app_apk",
    app_id = "com.example.app",
    assets = glob(["src/main/assets/**"]),
    assets_dir = "src/main/assets",
    custom_package = "com.example.app",
    manifest = "src/main/AndroidManifest.xml",
    manifest_values = {
        "minSdkVersion": "24",
        "targetSdkVersion": "34",
        "versionCode": "3",
        "versionName": "1.2",
    },
    min_os = {"android": "24"},
    deps = [
        ":resources",
        "//lib:resources",
        "//app/src/main/java/a",
        "//app/src/main/kotlin/b",
    ],
)
"#
        );
        assert!(imported.files["lib/BUILD.bazel"].contains("assets_dir"));
        assert_eq!(
            subjects(&imported),
            [
                "app/build.gradle: app/src/debug was not imported",
                "app/build.gradle: buildTypes release, staging were not imported",
                "app/build.gradle: productFlavors demo, full were not imported",
            ]
        );
    }

    #[test]
    fn an_android_app_below_the_lowest_min_sdk_fails() {
        let error = run(&[(
            "build.gradle",
            "plugins { id 'java-library' }
class Defaults { String applicationId; Integer minSdk }
class Android { String namespace; Defaults defaultConfig }
extensions.add('android', new Android(namespace: 'a.b', defaultConfig: new Defaults(applicationId: 'a.b', minSdk: 19)))
"
            .to_owned(),
        ), ("src/main/AndroidManifest.xml", "<manifest/>".to_owned())])
        .expect_err("too old");
        assert_eq!(
            error,
            "build.gradle: minSdk 19 is below 21, the lowest android_apk takes. Set minSdk = 21, which drops devices with an older API level, then run this again"
        );
    }

    #[test]
    fn an_android_build_needs_no_sdk_and_no_ndk() {
        let build = "plugins { id 'java-library' }
class Native {
    File path
    void setPath(File path) { this.path = path }
    void setPath(Object path) { this.path = new File(path.toString()) }
}
class Natives { Native cmake = new Native(); Native ndkBuild = new Native() }
class Android { Natives externalNativeBuild = new Natives() }
def android = new Android()
android.externalNativeBuild.cmake.path = 'CMakeLists.txt'
extensions.add('android', android)
afterEvaluate {
    def sdk = System.getenv('ANDROID_HOME')
    if (!sdk || !new File(sdk).directory) {
        throw new GradleException('SDK location not found')
    }
    if (android.externalNativeBuild.cmake.path) {
        throw new GradleException('the NDK licence is not accepted')
    }
}
group = 'com.example'
dependencies { implementation 'junit:junit:4.13.2' }
";
        let imported = run(&[
            ("settings.gradle", "includeBuild 'inner'\n".to_owned()),
            (
                "build.gradle",
                "plugins { id 'java-library' }\ndependencies { implementation 'com.example:inner:1' }\n"
                    .to_owned(),
            ),
            ("inner/settings.gradle", "rootProject.name = 'inner'\n".to_owned()),
            ("inner/build.gradle", build.to_owned()),
        ])
        .expect("imported");
        assert!(imported.manifest.contains("junit:junit"));
        assert_eq!(
            subjects(&imported),
            ["inner/build.gradle: externalNativeBuild was not imported"]
        );
    }

    #[test]
    fn gradle_runs_on_the_first_tier_compiler_and_keeps_the_java_options() {
        let build = "def used = java.lang.management.ManagementFactory.runtimeMXBean.inputArguments
def missing = ['-XX:TieredStopAtLevel=1', '-XX:ReservedCodeCacheSize=240m', '-XX:+UseSerialGC'] - used
if (missing) {
    throw new GradleException(\"missing $missing\")
}
";
        let _imported = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            ("build.gradle", build.to_owned()),
        ])
        .expect("imported");
    }

    #[test]
    fn a_broken_gradle_build_fails_with_the_words_of_gradle() {
        let error = run(&[(
            "app/build.gradle",
            "throw new GradleException('no luck')\n".to_owned(),
        )])
        .expect_err("broken");
        assert!(error.contains("app/build.gradle: "), "{error}");
        assert!(error.contains("no luck; Gradle ran with "), "{error}");
        assert!(
            error.ends_with("set JAVA_HOME if the project needs another Java"),
            "{error}"
        );
    }

    #[test]
    fn an_sbt_build_becomes_one_catalog() {
        let answer = r#"{
            "file": "@folder@/build.sbt",
            "libraries": [
                {"artifact": "cats-core_3", "group": "org.typelevel", "version": "2.13.0"},
                {"artifact": "munit_3", "exclusions": ["a:b"], "group": "org.scalameta", "version": "1.2.0"}
            ],
            "listed": true,
            "makes_plugins": false,
            "module": "org.app:app_3",
            "plugins": ["org.scalameta:sbt-scalafmt"],
            "repositories": ["https://repo1.maven.org/maven2/", "https://repo.example.com/"]
        }"#;
        let found = run(&[
            ("build.sbt", String::new()),
            ("project/build.sbt", String::new()),
            (
                "project/build.properties",
                "sbt.version = 1.11.7\n".to_owned(),
            ),
            ("other/build.sbt", String::new()),
            (
                "gradle/libs.versions.toml",
                "[libraries]\nbench = \"me.champeau.jmh:jmh-gradle-plugin:0.7.4\"\n".to_owned(),
            ),
            ("answer-1.json", answer.to_owned()),
        ])
        .expect("import");
        let catalog = &found.manifest;
        assert!(catalog.contains("cats-core"), "{catalog}");
        assert_eq!(
            found.repositories,
            [
                "https://maven-central.storage-download.googleapis.com/maven2/",
                "https://repo1.maven.org/maven2/",
                "https://repo.example.com/",
                "https://plugins.gradle.org/m2/",
            ]
        );
        assert_eq!(
            subjects(&found),
            [
                "build.sbt: build plugins: org.scalameta:sbt-scalafmt",
                "other/build.sbt: no other project lists this one, so it was not imported",
            ]
        );
    }

    #[test]
    fn libraries_built_for_another_scala_version_are_left_out() {
        let project = |module: &str, listed: bool, scala: &str, artifact: &str| {
            format!(
                r#"{{"file": "@folder@/build.sbt", "libraries": [{{"artifact": "{artifact}", "group": "org.typelevel", "version": "2.13.0"}}], "listed": {listed}, "module": "org.app:{module}", "scala": "{scala}"}}"#
            )
        };
        let found = run(&[
            ("build.sbt", String::new()),
            (
                "answer-1.json",
                project("core_3", true, "3.3.6", "cats-core_3"),
            ),
            (
                "answer-2.json",
                project("extra_3", true, "3.3.6", "cats-core_3"),
            ),
            (
                "answer-3.json",
                project("legacy_2.12", true, "2.12.20", "kittens_2.12"),
            ),
        ])
        .expect("import");
        assert_eq!(
            found.toolchains,
            [("scala".to_owned(), "3.3".to_owned())].into()
        );
        assert!(!found.manifest.contains("kittens"), "{}", found.manifest);
        assert!(
            unmoved(&found).iter().any(|note| note
                .contains("builds with Scala 2.12.20, and the workspace builds with Scala 3.3")),
            "{:?}",
            unmoved(&found)
        );
    }

    #[test]
    fn a_broken_sbt_build_fails_with_the_words_of_sbt() {
        for (version, expected) in [
            ("2.1.4", "app/build.sbt: no luck; sbt ran with "),
            (
                "0.13.18",
                "app/build.sbt: dx reads sbt 1 and newer, and the project uses 0.13.18",
            ),
        ] {
            let error = run(&[
                ("app/build.sbt", String::new()),
                (
                    "app/project/build.properties",
                    format!("sbt.version={version}\n"),
                ),
            ])
            .expect_err("broken");
            assert!(error.starts_with(expected), "{error}");
        }
    }

    #[test]
    fn maven_settings_that_change_the_build_are_reported() {
        let root = project(
            "<groupId>org.app</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging><modules><module>api</module></modules>
<build><resources><resource><directory>src/main/resources</directory><filtering>true</filtering></resource></resources>
<pluginManagement><plugins><plugin><artifactId>maven-compiler-plugin</artifactId><configuration><parameters>true</parameters><compilerArgs><arg>-Werror</arg><arg>-Xlint:-serial</arg><arg>-processorpath</arg></compilerArgs></configuration></plugin><plugin><artifactId>maven-surefire-plugin</artifactId><configuration><argLine>@{argLine} -Xmx1g --add-opens java.base/java.lang=ALL-UNNAMED -javaagent:target/agent.jar</argLine><systemPropertyVariables><app.mode>here</app.mode></systemPropertyVariables><environmentVariables><APP_ZONE>north</APP_ZONE></environmentVariables></configuration></plugin></plugins></pluginManagement>
<plugins><plugin><artifactId>maven-compiler-plugin</artifactId></plugin></plugins></build>",
        );
        let inherits = module("api", "");
        let imported = run(&[
            ("pom.xml", root),
            ("api/pom.xml", inherits),
            (
                "src/main/resources/app.properties",
                "version=${project.version}\n".to_owned(),
            ),
            ("src/main/resources/plain.properties", "a=b\n".to_owned()),
        ])
        .expect("import");
        assert_eq!(
            subjects(&imported),
            [
                "pom.xml: Maven fills in the placeholders of src/main/resources/app.properties, and Bazel packs them as written",
                "pom.xml: compiler options: -processorpath",
                "pom.xml: test JVM settings: argument -javaagent:target/agent.jar",
            ]
        );
        let both = [
            "javacopts = -Xlint:-serial",
            "jvm_flags = -Xmx1g --add-opens=java.base/java.lang=ALL-UNNAMED -Dapp.mode=here",
            "env = {\"APP_ZONE\": \"north\"}",
        ];
        assert_eq!(
            settings(&imported),
            ["", "api"]
                .iter()
                .flat_map(|folder| both.iter().map(move |line| format!("{folder}: {line}")))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn what_the_catalog_cannot_hold_is_reported() {
        let root = project(&format!(
            "<groupId>org.app</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging>
<modules><module>old</module><module>broken</module></modules>
<repositories><repository><id>own</id><url>https://repo.example/m2</url></repository></repositories>
<build><plugins><plugin><artifactId>maven-jar-plugin</artifactId></plugin><plugin><artifactId>shade</artifactId></plugin></plugins></build>
<profiles><profile><id>extra</id><dependencies>{}</dependencies></profile></profiles>
<dependencies>
{}{}{}</dependencies>",
            library("a:profiled:1", ""),
            library("a:lib:1.10", ""),
            library("a:moving:[1,2)", ""),
            library("a:disk:1", "<scope>system</scope><systemPath>${project.basedir}/x.jar</systemPath>"),
        ));
        let old = project(&format!(
            "<groupId>org.app</groupId><artifactId>old</artifactId><version>1</version>\n<dependencies>\n{}</dependencies>",
            library("a:lib:1.9", "")
        ));
        let broken = project(
            "<parent><groupId>gone</groupId><artifactId>gone</artifactId><version>1</version></parent><artifactId>broken</artifactId>",
        );
        let stray =
            project("<groupId>org.app</groupId><artifactId>stray</artifactId><version>1</version>");
        let imported = run(&[
            ("pom.xml", root),
            ("old/pom.xml", old),
            ("broken/pom.xml", broken),
            ("stray/pom.xml", stray),
        ])
        .expect("import");
        assert_eq!(
            imported.manifest,
            "[libraries]\nlib = { module = \"a:lib\", version = \"1.10\" }\n\n[bundles]\nruntime = [\"lib\"]\nruntime-old = [\"lib\"]\ntestRuntime-old = []\n"
        );
        assert_eq!(
            imported.repositories,
            [
                "https://maven-central.storage-download.googleapis.com/maven2/",
                "https://repo1.maven.org/maven2/",
                "https://repo.example/m2",
            ]
        );
        assert_eq!(
            subjects(&imported),
            [
                "broken/pom.xml: the file could not be read: Non-resolvable parent POM for gone:broken:1: no repository has the pom of gone:gone:1 and 'parent.relativePath' points at wrong local POM",
                "old/pom.xml:5: a:lib 1.9 becomes 1.10",
                "pom.xml: build plugins: shade",
                "pom.xml: the profile extra is off and adds a:profiled",
                "pom.xml:11: a:moving asks for any version in [1,2)",
                "pom.xml:12: a:disk is a jar on disk",
                "stray/pom.xml: no other project lists this one, so it was not imported",
            ]
        );
    }

    #[test]
    fn a_repository_address_that_cannot_be_fetched_fails_only_its_own_pom() {
        let root = project(&format!(
            "<groupId>org.app</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging>
<modules><module>broken</module></modules>
<dependencies>
{}</dependencies>",
            library("a:lib:1.10", "")
        ));
        let broken = project(
            "<groupId>org.app</groupId><artifactId>broken</artifactId><version>1</version>
<properties><repo.url>s3://bucket/releases</repo.url></properties>
<repositories><repository><id>own</id><url>${repo.url}</url></repository></repositories>
<dependencyManagement><dependencies>
<dependency><groupId>gone</groupId><artifactId>bom</artifactId><version>1</version><type>pom</type><scope>import</scope></dependency>
</dependencies></dependencyManagement>",
        );
        let imported = run_mirroring("central", &[("pom.xml", root), ("broken/pom.xml", broken)])
            .expect("import");
        assert_eq!(
            imported.manifest,
            "[libraries]\nlib = { module = \"a:lib\", version = \"1.10\" }\n\n[bundles]\nruntime = [\"lib\"]\n"
        );
        let notes = unmoved(&imported).join("\n");
        assert!(
            notes.contains("broken/pom.xml: the file could not be read: "),
            "{notes}"
        );
        assert!(
            notes.contains("the import cannot fetch from the repository s3://bucket/releases"),
            "{notes}"
        );
    }

    #[test]
    fn a_library_that_gradle_cannot_resolve_is_reported_with_the_reason() {
        let imported = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            (
                "build.gradle",
                "apply plugin: 'java-library'
repositories { maven { url = uri(central) } }
dependencies { implementation 'org.gone:lib' }
"
                .to_owned(),
            ),
        ])
        .expect("import");
        let notes = unmoved(&imported).join("\n");
        assert!(
            notes.contains("org.gone:lib has no version, because Gradle could not resolve it: "),
            "{notes}"
        );
    }

    fn serve(answers: &'static [(&'static str, &'static str)]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = format!("http://{}/m2", listener.local_addr().expect("address"));
        let _server = thread::spawn(move || {
            for (asked, stream) in listener.incoming().enumerate() {
                let mut stream = stream.expect("stream");
                let mut request = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                while request.read_line(&mut line).expect("request") > 2 {
                    line.clear();
                }
                let (status, body) = answers[asked.min(answers.len() - 1)];
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nRetry-After: 0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("answer");
            }
        });
        address
    }

    fn import_from(repository: &str) -> Result<Imported, String> {
        let pom = project(&format!(
            "<groupId>org.app</groupId><artifactId>app</artifactId><version>1</version>
<repositories><repository><id>own</id><url>{repository}</url></repository></repositories>
<dependencyManagement><dependencies>
<dependency><groupId>own</groupId><artifactId>bom</artifactId><version>1</version><type>pom</type><scope>import</scope></dependency>
</dependencies></dependencyManagement>
<dependencies><dependency><groupId>a</groupId><artifactId>lib</artifactId></dependency></dependencies>"
        ));
        run_mirroring("central", &[("pom.xml", pom)])
    }

    #[test]
    fn a_busy_repository_is_asked_again() {
        const BOM: &str = "<project><modelVersion>4.0.0</modelVersion><groupId>own</groupId><artifactId>bom</artifactId><version>1</version><packaging>pom</packaging><dependencyManagement><dependencies><dependency><groupId>a</groupId><artifactId>lib</artifactId><version>1.10</version></dependency></dependencies></dependencyManagement></project>";
        for busy in ["429 Too Many Requests", "500 Internal Server Error"] {
            let answers = Vec::leak(vec![(busy, ""), ("200 OK", BOM)]);
            let imported = import_from(&serve(answers)).expect(busy);
            assert!(
                imported.manifest.contains("version = \"1.10\""),
                "{busy}: {}",
                imported.manifest
            );
        }
    }

    #[test]
    fn a_pom_that_cannot_be_fetched_fails_the_whole_import() {
        let error = import_from(&serve(&[("403 Forbidden", "")])).expect_err("unauthorized");
        assert!(error.contains("own:bom:1: http://127.0.0.1:"), "{error}");
        assert!(error.contains("answered 403"), "{error}");
    }

    #[test]
    fn a_version_that_gradle_cannot_fetch_fails_the_whole_import() {
        let repository = serve(&[("401 Unauthorized", "")]);
        let error = run(&[
            ("settings.gradle", "rootProject.name = 'app'\n".to_owned()),
            (
                "build.gradle",
                format!(
                    "apply plugin: 'java-library'
repositories {{ maven {{ url = uri('{repository}'); allowInsecureProtocol = true }} }}
dependencies {{ implementation 'org.gone:lib:+' }}
"
                ),
            ),
        ])
        .expect_err("unauthorized");
        assert!(error.contains("org.gone:lib: "), "{error}");
        assert!(error.contains("401"), "{error}");
    }

    #[test]
    fn an_import_that_reads_no_project_fails() {
        let error = run(&[("pom.xml", "<project><nope".to_owned())]).expect_err("broken pom");
        assert!(error.starts_with("pom.xml: "), "{error}");
    }

    #[test]
    fn a_missing_tool_exits_2() {
        let jar = Path::new("/x.jar").display();
        assert_eq!(run_process(&[format!("--reader-jar={jar}")]), 2i32);
    }
}
