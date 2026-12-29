#[cfg(test)]
mod tests {
    const COMPILE: &str = "import os, runpy, sys
version = '{}.{}'.format(*sys.version_info[:2])
tool, root, *preload = sys.argv[1:]
for name in preload:
    __import__(name)
os.chdir(root)
sys.argv = [tool, '--invalidation-mode', 'unchecked-hash', '--expect-version', version, '--stdlib', 'lib']
runpy.run_path(tool, run_name='__main__')
";

    fn bytecode(test: &str, preload: &[&str]) -> Vec<u8> {
        let root = dx_testing::scratch_dir(test);
        drop(dx_testing::write_at(
            &root,
            "lib/module.py",
            "def JSONDecoder(object_pairs_hook, namespaceURI, documentElement): pass\n",
        ));
        let tool = dx_testing::path_text(&dx_testing::env_file("DX_TOOL"));
        let root_text = dx_testing::path_text(&root);
        let mut args = vec!["-I", "-S", "-B", "-c", COMPILE, &tool, &root_text];
        args.extend(preload);
        let run = dx_testing::must(
            dx_testing::run(&dx_testing::env_file("DX_PYTHON"), &args, &[]),
            "compile the library",
        );
        dx_testing::assert_success(&run);
        let mut files = dx_testing::must(
            std::fs::read_dir(root.join("lib/__pycache__")),
            "list the bytecode",
        );
        let file = dx_testing::must(files.next().expect("no bytecode"), "read the entry");
        dx_testing::read_bytes(&file.path())
    }

    #[test]
    fn bytecode_does_not_depend_on_the_modules_the_compiler_loaded() {
        assert_eq!(
            bytecode("plain", &[]),
            bytecode("preloaded", &["json", "xml.dom.minidom"])
        );
    }
}
