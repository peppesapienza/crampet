use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use async_trait::async_trait;
use crampet_device::{DriverAddress, UiDriver};
use crampet_primitives::CrampetError;

use super::*;

const DEVICE: &str = "sim-1";

#[derive(Default)]
struct FakeDriver {
    stops: AtomicU32,
    exited: AtomicBool,
    is_stuck: bool,
}

#[async_trait]
impl LaunchedDriver for FakeDriver {
    fn ui(&self) -> Arc<dyn UiDriver> {
        unreachable!("nothing drives here")
    }

    fn address(&self) -> Option<DriverAddress> {
        None
    }

    async fn has_exited(&self) -> bool {
        self.exited.load(Ordering::SeqCst)
    }

    async fn answers(&self) -> bool {
        !self.is_stuck && !self.has_exited().await
    }

    fn log_to(&self, _: Option<(&Path, &SecretRedaction)>) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }
}

fn reusable(running: &Arc<FakeDriver>) -> ReusableDriver {
    ReusableDriver {
        running: running.clone(),
        claim: Arc::new(()),
        device: DeviceId::new(DEVICE),
        locale: DeviceLocale::default(),
        products: PathBuf::from("/a.xctestrun"),
        uses: 0,
        seen: SeenSecrets::of(&SecretRedaction::none()),
        lease: None,
    }
}

fn stops(driver: &FakeDriver) -> u32 {
    driver.stops.load(Ordering::SeqCst)
}

/// Whether a session in `locale` gets the kept driver.
async fn is_handed_over(kept: &KeptDrivers, keeps_driver: bool, locale: &str) -> bool {
    let (locale, keeper) = (DeviceLocale::new(locale).unwrap(), Keeper::new());
    let handover = Handover::new(kept, keeps_driver.then_some(&keeper), &locale);
    let claim = handover.take(&DeviceId::new(DEVICE)).await;
    let taken = handover.slot().take();
    assert_eq!(claim.is_some(), taken.is_some());
    let is_handed_over = taken.is_some();
    if let Some(taken) = taken {
        drop(taken.release());
    }
    is_handed_over
}

#[tokio::test]
async fn the_next_session_gets_the_driver_once() {
    // Given a kept driver
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    kept.keep(reusable(&driver), &Keeper::new()).await;

    // When / then only the first session gets it
    assert!(is_handed_over(&kept, true, "en_US").await);
    assert!(!is_handed_over(&kept, true, "en_US").await);
    assert_eq!(stops(&driver), 0);
}

#[tokio::test]
async fn a_session_that_cant_use_the_driver_stops_it() {
    // Given a driver stuck, a session that keeps none, or one in another locale
    for (name, is_stuck, keeps_driver, locale) in [
        ("stuck", true, true, "en_US"),
        ("keeps none", false, false, "en_US"),
        ("another locale", false, true, "de_DE"),
    ] {
        let kept = KeptDrivers::default();
        let driver = Arc::new(FakeDriver {
            is_stuck,
            ..FakeDriver::default()
        });
        kept.keep(reusable(&driver), &Keeper::new()).await;

        // When / then it isn't handed over and stops
        assert!(!is_handed_over(&kept, keeps_driver, locale).await, "{name}");
        assert_eq!(stops(&driver), 1, "{name}");
    }
}

#[tokio::test]
async fn a_driver_from_other_products_or_that_has_exited_is_stopped() {
    // Given a session about to reuse a driver built from `/a.xctestrun`
    let nothing = SecretRedaction::none();
    let reuse = async |driver: &Arc<FakeDriver>, products: &str| {
        let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
        let keeper = Keeper::new();
        let handover = Handover::new(&kept, Some(&keeper), &locale);
        *handover.slot() = Some(kept.guard(reusable(driver)));
        let reused = handover.reuse(Path::new(products), Path::new("/log"), &nothing);
        reused.await.map(StopOnDrop::release).is_some()
    };

    let driver = Arc::default();

    // When / then only the same running products are reused
    assert!(reuse(&driver, "/a.xctestrun").await);
    assert_eq!(stops(&driver), 0);
    assert!(!reuse(&driver, "/b.xctestrun").await);
    assert_eq!(stops(&driver), 1);

    let exited = Arc::new(FakeDriver::default());
    exited.exited.store(true, Ordering::SeqCst);
    assert!(!reuse(&exited, "/a.xctestrun").await);
}

#[tokio::test]
async fn a_driver_goes_only_to_a_session_that_hides_the_secrets_it_typed() {
    // Given a driver that typed the PIN 4321
    let hiding = |secrets: &[(&str, &str)]| SecretRedaction::new(secrets.iter().copied());
    for (next, is_reused) in [
        (hiding(&[("PIN", "4321"), ("PASSWORD", "hunter2")]), true),
        (hiding(&[("PIN", "1234")]), false),
        (SecretRedaction::none(), false),
    ] {
        let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
        let (driver, keeper) = (Arc::default(), Keeper::new());
        let handover = Handover::new(&kept, Some(&keeper), &locale);
        *handover.slot() = Some(kept.guard(ReusableDriver {
            seen: SeenSecrets::of(&hiding(&[("PIN", "4321")])),
            ..reusable(&driver)
        }));

        // When a session with other secrets reuses it
        let reused = handover.reuse(Path::new("/a.xctestrun"), Path::new("/log"), &next);

        // Then it is reused or else stopped
        assert_eq!(reused.await.map(StopOnDrop::release).is_some(), is_reused);
        assert_eq!(stops(&driver), u32::from(!is_reused));
    }
}

#[tokio::test(start_paused = true)]
async fn an_idle_driver_is_stopped_after_its_limit_counted_from_its_last_run() {
    // Given a driver handed over just before its limit, then kept again
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    let nearly = KeptDrivers::IDLE_LIMIT.mul_f64(0.99);
    kept.keep(reusable(&driver), &Keeper::new()).await;
    tokio::time::sleep(nearly).await;
    assert!(is_handed_over(&kept, true, "en_US").await);

    kept.keep(reusable(&driver), &Keeper::new()).await;

    // When / Then: the first stay's timer doesn't count, the second's does
    tokio::time::sleep(nearly).await;
    assert_eq!(stops(&driver), 0);
    tokio::time::sleep(KeptDrivers::IDLE_LIMIT.mul_f64(0.02)).await;
    kept.stopped().await;
    assert_eq!(stops(&driver), 1);
    assert!(!is_handed_over(&kept, true, "en_US").await);
}

#[tokio::test]
async fn a_worn_out_driver_isnt_kept() {
    // Given a driver at its last use
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    let worn = ReusableDriver {
        uses: KeptDrivers::MAX_USES - 1,
        ..reusable(&driver)
    };

    // When it is kept
    kept.keep(worn, &Keeper::new()).await;

    // Then it is stopped and not handed over
    assert_eq!(stops(&driver), 1);
    assert!(!is_handed_over(&kept, true, "en_US").await);
}

#[tokio::test]
async fn letting_all_go_and_dropping_a_taken_driver_stop_it() {
    // Given a kept driver
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    let keeper = kept.keeper(Path::new("/a"));
    kept.keep(reusable(&driver), &keeper).await;

    // When / then each way of letting go stops it
    kept.let_go(None);
    kept.stopped().await;
    assert_eq!(stops(&driver), 1);
    drop(kept.guard(reusable(&driver)));
    kept.stopped().await;
    assert_eq!(stops(&driver), 2);
}

#[tokio::test]
async fn letting_a_project_go_stops_its_driver_and_the_one_its_run_would_keep() {
    // Given two projects' drivers
    let kept = KeptDrivers::default();
    let (one, other) = (Arc::default(), Arc::default());
    let keeper = kept.keeper(Path::new("/one"));
    kept.keep(reusable(&one), &keeper).await;
    let elsewhere = ReusableDriver {
        device: DeviceId::new("sim-2"),
        ..reusable(&other)
    };
    kept.keep(elsewhere, &kept.keeper(Path::new("/other")))
        .await;

    // When one project is let go
    kept.let_go(Some(Path::new("/one")));
    kept.stopped().await;

    // Then only its driver stops, and what a run under way would keep
    assert_eq!((stops(&one), stops(&other)), (1, 0));

    kept.keep(reusable(&one), &keeper).await;
    assert_eq!(stops(&one), 2, "a run that was under way");
    kept.keep(reusable(&one), &kept.keeper(Path::new("/one")))
        .await;
    assert_eq!(stops(&one), 2, "one that started since");
}

#[tokio::test(start_paused = true)]
async fn an_idle_driver_is_stopped_when_another_process_wants_its_device() {
    // Given an idle driver whose device nobody wants
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    let claim = Arc::new(NotedClaim::default());
    let wanted = ReusableDriver {
        claim: claim.clone(),
        ..reusable(&driver)
    };
    kept.keep(wanted, &Keeper::new()).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(stops(&driver), 0);

    // When another wants it
    claim.1.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(1)).await;
    kept.stopped().await;

    // Then it is stopped, its claim told it is ending
    assert_eq!(stops(&driver), 1);
    assert_eq!(*claim.0.lock().unwrap(), ["idle", "ending"]);
}

/// What it was told, and whether the device is wanted.
#[derive(Debug, Default)]
struct NotedClaim(Mutex<Vec<&'static str>>, AtomicBool);

impl DeviceClaim for NotedClaim {
    fn ending(&self) {
        self.0.lock().unwrap().push("ending");
    }

    fn continuing(&self) {
        self.0.lock().unwrap().push("continuing");
    }

    fn idle(&self) {
        self.0.lock().unwrap().push("idle");
    }

    fn is_wanted(&self) -> bool {
        self.1.load(Ordering::SeqCst)
    }
}

#[tokio::test]
async fn replacing_a_taken_driver_keeps_the_device_in_use() {
    // Given a taken driver from other products
    let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
    let keeper = Keeper::new();
    let (driver, claim) = (Arc::default(), Arc::new(NotedClaim::default()));
    let handover = Handover::new(&kept, Some(&keeper), &locale);
    *handover.slot() = Some(kept.guard(ReusableDriver {
        claim: claim.clone(),
        ..reusable(&driver)
    }));

    // When the session finds it can't reuse it
    let reused = handover
        .reuse(
            Path::new("/b.xctestrun"),
            Path::new("/log"),
            &SecretRedaction::none(),
        )
        .await;

    // Then the claim carries on for its replacement
    assert!(reused.is_none());
    assert_eq!(*claim.0.lock().unwrap(), ["ending", "continuing"]);
}

#[tokio::test]
async fn a_failed_preparation_doesnt_wear_the_driver_out() {
    // Given a kept driver
    let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
    let keeper = Keeper::new();
    let driver = Arc::default();
    kept.keep(reusable(&driver), &Keeper::new()).await;

    // When it is taken and given back unused, as often as it may be used
    for _ in 0..KeptDrivers::MAX_USES {
        let handover = Handover::new(&kept, Some(&keeper), &locale);
        assert!(handover.take(&DeviceId::new(DEVICE)).await.is_some());
        handover.give_back(None).await;
    }

    // Then it still runs and is handed over
    assert_eq!(stops(&driver), 0);
    assert!(is_handed_over(&kept, true, "en_US").await);
}
