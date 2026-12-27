use clap::error::ErrorKind;
use clap::{Args, Parser};
use dx_clap_errors::parse_error;
use dx_error::stdio::write_line;
use dx_error::tool::{Failure, reject, usage};
use std::io;

pub const USAGE: &str = "dx run <APP> -- [OPTIONS]";

#[derive(Args, Clone, Debug, Default, Eq, PartialEq)]
pub struct AppRun {
    #[arg(
        long,
        value_name = "NAME",
        help = "Device to run on [default: the running one, else one dx starts]"
    )]
    pub device: Option<String>,
    #[arg(
        long,
        conflicts_with = "no_open",
        help = "Follow the app's log until you press Ctrl-C"
    )]
    pub log: bool,
    #[arg(long, help = "Open the copy of the app that is already on the device")]
    pub no_install: bool,
    #[arg(long, help = "Install the app and do not open it")]
    pub no_open: bool,
}

#[inline]
pub fn parse<T>(args: &[String]) -> Result<Option<T>, Failure>
where
    T: Parser,
{
    match T::try_parse_from(args) {
        Ok(cli) => Ok(Some(cli)),
        Err(error) if error.kind() == ErrorKind::DisplayHelp => {
            write_line(
                &mut io::stdout().lock(),
                format_args!("{}", error.to_string().trim_end()),
            )
            .map_err(|failed| reject(format!("cannot print the help: {failed}")))?;
            Ok(None)
        }
        Err(error) => Err(usage(parse_error(&error, args))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Parser)]
    #[command(no_binary_name = true, override_usage = USAGE)]
    struct Cli {
        #[command(flatten)]
        run: AppRun,
    }

    fn parsed(args: &[&str]) -> Result<Option<AppRun>, Failure> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse::<Cli>(&owned).map(|cli| cli.map(|cli| cli.run))
    }

    #[test]
    fn flags_say_where_to_run_and_what_to_leave_out() {
        assert_eq!(parsed(&[]), Ok(Some(AppRun::default())));
        for device in [&["--device", "Pixel 9"][..], &["--device=Pixel 9"]] {
            assert_eq!(
                parsed(device),
                Ok(Some(AppRun {
                    device: Some("Pixel 9".to_owned()),
                    ..AppRun::default()
                }))
            );
        }
        assert_eq!(
            parsed(&["--no-install", "--no-open"]),
            Ok(Some(AppRun {
                no_install: true,
                no_open: true,
                ..AppRun::default()
            }))
        );
    }

    #[test]
    fn help_prints_and_runs_nothing() {
        assert_eq!(parsed(&["--help"]), Ok(None));
    }

    #[test]
    fn a_wrong_flag_is_a_usage_error_that_names_it() {
        for (args, named) in [
            (&["--serial", "x"][..], "--serial"),
            (&["--device"], "--device"),
            (&["--log", "--no-open"], "--no-open"),
        ] {
            let failure = parsed(args).expect_err("refused");
            assert_eq!(failure.code, 2, "{args:?}");
            assert!(
                failure.message.contains(named),
                "{args:?}: {}",
                failure.message
            );
        }
    }
}
