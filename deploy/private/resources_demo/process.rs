use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [.., input, output] = args.as_slice() else {
        eprintln!("usage: resources_demo_processor [FLAG]... INPUT OUTPUT");
        return ExitCode::from(2);
    };
    let body = match std::fs::read(input) {
        Ok(body) => body,
        Err(error) => {
            eprintln!("resources_demo_processor: {input}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut staged = b"DX-RESOURCES-DEMO-V1\n".to_vec();
    staged.extend_from_slice(&body);
    if let Err(error) = std::fs::write(output, staged) {
        eprintln!("resources_demo_processor: {output}: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
