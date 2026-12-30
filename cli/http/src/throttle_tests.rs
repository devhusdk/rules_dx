use super::*;

const LIMITED: StatusCode = StatusCode::TOO_MANY_REQUESTS;
const URL: &str = "https://registry.example/a";

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

const fn refusal(after: Option<Duration>) -> Refusal {
    Refusal {
        after,
        status: LIMITED,
    }
}

fn settings() -> Settings {
    Settings {
        first_backoff: seconds(1),
        max_backoff: seconds(4),
        idle_timeout: seconds(30),
        ..Settings::default()
    }
}

#[test]
fn refusals_in_a_row_wait_longer_and_an_answer_starts_over() {
    let settings = settings();
    let mut host = Limit::default();
    let mut now = Instant::now();
    let mut refuse = |refused: &mut Limit| {
        refused.refuse(true, now, refusal(None), &settings);
        let left = refused.left(now).expect("open");
        now += left;
        left
    };
    let waits = [(); 4].map(|()| refuse(&mut host));
    assert_eq!(waits, [1, 2, 4, 4].map(seconds));
    host.answer();
    assert_eq!(refuse(&mut host), seconds(1));
}

#[test]
fn requests_refused_together_pause_the_host_once() {
    let settings = settings();
    let mut host = Limit::default();
    let now = Instant::now();
    for _ in 0..16 {
        host.refuse(false, now, refusal(None), &settings);
    }
    assert_eq!(host.left(now), Ok(seconds(1)));
    for _ in 0..16 {
        host.refuse(false, now, refusal(Some(seconds(20))), &settings);
    }
    assert_eq!(host.left(now), Ok(seconds(20)));
    host.answer();
    assert_eq!(host.left(now), Ok(seconds(20)));
}

#[test]
fn a_host_that_only_refuses_is_given_up_after_the_idle_timeout() {
    let settings = settings();
    let start = Instant::now();
    for after in [None, Some(Duration::ZERO), Some(seconds(9))] {
        let mut host = Limit::default();
        let mut now = start;
        host.refuse(false, now, refusal(after), &settings);
        while let Ok(left) = host.left(now) {
            assert!(!left.is_zero(), "{after:?}: a refused host gets a pause");
            now += left;
            assert!(now - start <= settings.idle_timeout, "{after:?}");
            host.refuse(true, now, refusal(after), &settings);
        }
    }
    let mut never = Limit::default();
    never.refuse(false, start, refusal(Some(Duration::MAX)), &settings);
    assert_eq!(never.left(start), Err(LIMITED));
}

#[test]
fn a_late_answer_does_not_reopen_a_host_that_was_given_up() {
    let settings = settings();
    let throttles = Throttles::default();
    let refused = |attempt: &mut dyn FnMut() -> Result<(), Failure>| {
        throttles
            .pass(URL, &settings, attempt)
            .map_err(Failure::into_error)
    };
    let error = Error::Status {
        url: URL.to_owned(),
        code: LIMITED.as_u16(),
    };
    let late = refused(&mut || {
        let overtaking = refused(&mut || {
            Err(Failure::Throttled(
                error.clone(),
                refusal(Some(Duration::MAX)),
            ))
        });
        assert_eq!(overtaking, Err(error.clone()));
        Ok(())
    });
    assert_eq!(late, Ok(()));
    let next = refused(&mut || panic!("the host was asked again"));
    assert_eq!(next, Err(error));
}

#[test]
fn a_host_that_answers_between_refusals_is_not_given_up() {
    let pause = Duration::from_nanos(1);
    let settings = Settings {
        first_backoff: pause,
        max_backoff: pause,
        idle_timeout: pause * 2,
        ..Settings::default()
    };
    let status = |code| Error::Status {
        url: URL.to_owned(),
        code,
    };
    for answer in [Ok(()), Err(status(404))] {
        let throttles = Throttles::default();
        for _url in 0..4 {
            let mut replies = [
                Err(Failure::Throttled(status(LIMITED.as_u16()), refusal(None))),
                answer.clone().map_err(Failure::Final),
            ]
            .into_iter();
            let outcome = throttles.pass(URL, &settings, || replies.next().expect("a reply"));
            assert_eq!(outcome.map_err(Failure::into_error), answer);
        }
    }
}
