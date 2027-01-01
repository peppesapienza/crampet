use std::sync::{Arc, Mutex};
use std::time::Duration;

use crampet_device::{DeviceClaim, DeviceId, DeviceInfo, DeviceState, OsVersion};
use crampet_primitives::error::Code;

use super::{Holder, Request, SimulatorClaim, Stage, driver_groups};
use crate::files::{open_lock_file, try_lock};
use crate::simulator::SimctlLifecycle;
use crate::test_support::{FakeProcessRunner, Reply, Temporary};

fn iphone() -> DeviceInfo {
    DeviceInfo::new(
        DeviceId::new("UDID-1"),
        "iPhone 17",
        "iOS",
        OsVersion::new(vec![27, 0]),
        DeviceState::Booted,
    )
}

fn lifecycle(runner: &FakeProcessRunner, claims: &Temporary) -> SimctlLifecycle {
    SimctlLifecycle::new(runner.clone()).with_claims_directory(&claims.0)
}

fn driver_line(group: u32, id: &str) -> String {
    format!(
        "{group:>5} /Applications/Xcode 27.app/Contents/Developer/usr/bin/xcodebuild \
         test-without-building -xctestrun /cache/CrampetDriver.xctestrun -destination id={id} \
         -only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe\n"
    )
}

/// A claim on the iPhone 17 in a folder of its own, and the lifecycle that made it.
async fn claimed() -> (SimctlLifecycle, SimulatorClaim, Temporary) {
    let claims = Temporary::folder("crampet-claims");
    let lifecycle = lifecycle(&FakeProcessRunner::default(), &claims);
    let claim = lifecycle
        .claim_named(&iphone().id, &iphone().name)
        .await
        .unwrap();
    (lifecycle, claim, claims)
}

#[tokio::test]
async fn a_claimed_simulator_is_refused_until_it_is_let_go() {
    // Given a claimed simulator
    let (lifecycle, claim, _claims) = claimed().await;
    let device = iphone();

    // When it and another one are claimed
    let again = lifecycle.claim_named(&device.id, &device.name).await;
    let other = lifecycle
        .claim_named(&DeviceId::new("UDID-2"), &device.name)
        .await;

    // Then only the held one is refused
    let error = again.unwrap_err();
    assert_eq!(error.code, Code::DeviceUnavailable);
    assert_eq!(
        error.message,
        "iPhone 17 (UDID-1) is in use by another session of this Crampet"
    );
    other.expect("another is free");

    // When it's claimed after being let go
    drop(claim);

    // Then it's free again
    lifecycle
        .claim_named(&device.id, &device.name)
        .await
        .expect("free again");
}

#[tokio::test]
async fn the_refusal_names_the_process_that_has_it() {
    // Given a lock another process holds, which hasn't said who it is
    let claims = Temporary::folder("crampet-claims");
    let path = claims.0.join("UDID-1.lock");
    let file = open_lock_file(&path).unwrap();
    assert!(try_lock(&file, &path).unwrap());
    let lifecycle = lifecycle(&FakeProcessRunner::default(), &claims);
    let device = iphone();

    // When the simulator is claimed
    let error = lifecycle
        .claim_named(&device.id, &device.name)
        .await
        .unwrap_err();

    // Then it's some other Crampet
    assert!(
        error.message.ends_with("in use by another Crampet"),
        "{}",
        error.message
    );

    // When the holder has said who it is
    let claim = SimulatorClaim {
        file,
        request: Request::path(&path),
    };
    claim.write(&Holder {
        pid: 1,
        program: "crampet".to_owned(),
        stage: Stage::Running,
    });
    let error = lifecycle
        .claim_named(&device.id, &device.name)
        .await
        .unwrap_err();

    // Then the refusal names it
    assert!(
        error.message.ends_with("in use by crampet (process 1)"),
        "{}",
        error.message
    );
}

#[tokio::test(start_paused = true)]
async fn a_session_that_is_ending_is_waited_for() {
    // Given a holder that is ending
    let (lifecycle, claim, _claims) = claimed().await;
    claim.ending();
    let device = iphone();
    let mut next = Box::pin(lifecycle.claim_named(&device.id, &device.name));

    // When another claims it
    let waited = tokio::time::timeout(Duration::from_millis(150), &mut next).await;

    // Then it waits, and gets it once the other lets go
    assert!(waited.is_err(), "it waits while the other one ends");
    drop(claim);
    next.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_idle_simulator_is_asked_for() {
    // Given a holder that keeps its simulator idle
    let (lifecycle, claim, _claims) = claimed().await;
    claim.idle();
    assert!(!claim.is_wanted());
    let device = iphone();
    let mut next = Box::pin(lifecycle.claim_named(&device.id, &device.name));

    // When another claims it
    let waited = tokio::time::timeout(Duration::from_millis(150), &mut next).await;

    // Then the holder is asked, and the other waits for its answer
    assert!(waited.is_err(), "it waits for an answer");
    assert!(claim.is_wanted());

    // When the holder ends
    claim.ending();
    drop(claim);
    let claim = next.await.unwrap();

    // Then the request is gone
    assert!(!claim.is_wanted());
}

#[tokio::test(start_paused = true)]
async fn an_idle_simulator_its_holder_uses_again_is_refused() {
    // Given another waiting for an idle simulator
    let (lifecycle, claim, _claims) = claimed().await;
    claim.idle();
    let device = iphone();
    let mut next = Box::pin(lifecycle.claim_named(&device.id, &device.name));
    let waited = tokio::time::timeout(Duration::from_millis(150), &mut next).await;
    assert!(waited.is_err());

    // When the holder carries on
    claim.continuing();
    let error = next.await.unwrap_err();

    // Then the other is refused and takes its request back
    assert_eq!(error.code, Code::DeviceUnavailable);
    assert!(!claim.is_wanted());
}

#[tokio::test(start_paused = true)]
async fn a_holder_that_never_answers_is_given_up_on() {
    // Given an idle holder that says nothing
    let (lifecycle, claim, _claims) = claimed().await;
    claim.idle();
    let device = iphone();

    // When another claims it
    let started = tokio::time::Instant::now();
    let claimed = lifecycle.claim_named(&device.id, &device.name).await;

    // Then it gives up after the wait
    claimed.unwrap_err();
    assert!(started.elapsed() >= super::IDLE_WAIT);
}

/// The holder rewrites the file as it stops, and empties it as it lets go.
#[tokio::test(start_paused = true)]
async fn a_file_caught_mid_write_doesnt_end_a_long_wait() {
    // Given another waiting for an idle simulator
    let (lifecycle, claim, _claims) = claimed().await;
    claim.idle();
    let device = iphone();
    let mut next = Box::pin(lifecycle.claim_named(&device.id, &device.name));
    let waited = tokio::time::timeout(Duration::from_millis(400), &mut next).await;
    assert!(waited.is_err());

    // When the holder's file is read empty
    claim.file.set_len(0).unwrap();
    let waited = tokio::time::timeout(Duration::from_millis(100), &mut next).await;

    // Then it still waits, and gets the simulator once it's let go
    assert!(waited.is_err(), "it may be being written");
    drop(claim);
    next.await.unwrap();
}

/// A driver that only SIGKILL ends.
#[tokio::test(start_paused = true)]
async fn a_driver_left_behind_is_stopped_before_the_simulator_is_used() {
    // Given a driver still running on this simulator, and one on another
    let claims = Temporary::folder("crampet-claims");
    let running = Arc::new(Mutex::new(true));
    let runner = {
        let running = running.clone();
        FakeProcessRunner::replying(move |command| {
            let mut running = running.lock().unwrap();
            if command.executable.ends_with("kill") {
                *running &= command.arguments[0] != "-KILL";
                return Reply::default();
            }
            let others = driver_line(50, "UDID-2");
            Reply::stdout(if *running {
                others + &driver_line(41, "UDID-1")
            } else {
                others
            })
        })
    };

    // When the simulator is claimed
    lifecycle(&runner, &claims)
        .claim_named(&iphone().id, &iphone().name)
        .await
        .unwrap();

    // Then only its process group is terminated, then killed
    let kills: Vec<Vec<String>> = runner
        .commands()
        .into_iter()
        .filter(|command| command.executable.ends_with("kill"))
        .map(|command| command.arguments)
        .collect();
    assert_eq!(kills, [["-TERM", "-41"], ["-KILL", "-41"]]);
}

#[test]
fn only_crampets_driver_on_that_simulator_is_one() {
    // Given a process list with look-alikes and a simulator whose id starts the same
    let id = DeviceId::new("UDID-1");
    let others = "\
        1 /sbin/launchd\n\
        60 xcodebuild test-without-building -destination id=UDID-1 -only-testing:AppUITests\n\
        61 tail -f id=UDID-1 testServe\n";
    let processes = format!(
        "{others}{}{}",
        driver_line(41, "UDID-1"),
        driver_line(50, "UDID-12")
    );

    // When / Then only Crampet's driver on this one is found
    assert_eq!(driver_groups(&processes, &id), [41].into());
    assert!(driver_groups("", &id).is_empty());
}
