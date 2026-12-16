use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use async_trait::async_trait;
use crampet_device::UiDriver;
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
    }
}

fn stops(driver: &FakeDriver) -> u32 {
    driver.stops.load(Ordering::SeqCst)
}

/// Whether a session in `locale` gets the kept driver.
async fn is_handed_over(kept: &KeptDrivers, keeps_driver: bool, locale: &str) -> bool {
    let locale = DeviceLocale::new(locale).unwrap();
    let handover = Handover::new(kept, keeps_driver, &locale);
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
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    kept.keep(reusable(&driver)).await;

    assert!(is_handed_over(&kept, true, "en_US").await);
    assert!(!is_handed_over(&kept, true, "en_US").await);
    assert_eq!(stops(&driver), 0);
}

#[tokio::test]
async fn a_session_that_cant_use_the_driver_stops_it() {
    for (is_stuck, keeps_driver, locale) in [
        (true, true, "en_US"),
        (false, false, "en_US"),
        (false, true, "de_DE"),
    ] {
        let kept = KeptDrivers::default();
        let driver = Arc::new(FakeDriver {
            is_stuck,
            ..FakeDriver::default()
        });
        kept.keep(reusable(&driver)).await;

        assert!(!is_handed_over(&kept, keeps_driver, locale).await);
        assert_eq!(stops(&driver), 1);
    }
}

#[tokio::test]
async fn a_driver_from_other_products_or_that_has_exited_is_stopped() {
    let nothing = SecretRedaction::none();
    let reuse = async |driver: &Arc<FakeDriver>, products: &str| {
        let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
        let handover = Handover::new(&kept, true, &locale);
        *handover.slot() = Some(kept.guard(reusable(driver)));
        let reused = handover.reuse(Path::new(products), Path::new("/log"), &nothing);
        reused.await.map(StopOnDrop::release).is_some()
    };

    let driver = Arc::default();
    assert!(reuse(&driver, "/a.xctestrun").await);
    assert_eq!(stops(&driver), 0);
    assert!(!reuse(&driver, "/b.xctestrun").await);
    assert_eq!(stops(&driver), 1);

    let exited = Arc::new(FakeDriver::default());
    exited.exited.store(true, Ordering::SeqCst);
    assert!(!reuse(&exited, "/a.xctestrun").await);
}

#[tokio::test(start_paused = true)]
async fn an_idle_driver_is_stopped_after_its_limit_counted_from_its_last_run() {
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    let nearly = KeptDrivers::IDLE_LIMIT.mul_f64(0.99);
    kept.keep(reusable(&driver)).await;
    tokio::time::sleep(nearly).await;
    assert!(is_handed_over(&kept, true, "en_US").await);

    kept.keep(reusable(&driver)).await;
    tokio::time::sleep(nearly).await;
    assert_eq!(stops(&driver), 0, "the first stay's timer doesn't count");
    tokio::time::sleep(KeptDrivers::IDLE_LIMIT.mul_f64(0.02)).await;
    kept.stopped().await;
    assert_eq!(stops(&driver), 1);
    assert!(!is_handed_over(&kept, true, "en_US").await);
}

#[tokio::test]
async fn a_worn_out_driver_isnt_kept() {
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    kept.keep(ReusableDriver {
        uses: KeptDrivers::MAX_USES - 1,
        ..reusable(&driver)
    })
    .await;

    assert_eq!(stops(&driver), 1);
    assert!(!is_handed_over(&kept, true, "en_US").await);
}

#[tokio::test]
async fn stopping_all_and_dropping_a_taken_driver_stop_it() {
    let (kept, driver) = (KeptDrivers::default(), Arc::default());
    kept.keep(reusable(&driver)).await;
    kept.stop_all().await;
    assert_eq!(stops(&driver), 1);

    drop(kept.guard(reusable(&driver)));
    kept.stopped().await;
    assert_eq!(stops(&driver), 2);
}

#[derive(Debug, Default)]
struct NotedClaim(Mutex<Vec<&'static str>>);

impl DeviceClaim for NotedClaim {
    fn ending(&self) {
        self.0.lock().unwrap().push("ending");
    }

    fn continuing(&self) {
        self.0.lock().unwrap().push("continuing");
    }
}

#[tokio::test]
async fn replacing_a_taken_driver_keeps_the_device_in_use() {
    let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
    let (driver, claim) = (Arc::default(), Arc::new(NotedClaim::default()));
    let handover = Handover::new(&kept, true, &locale);
    *handover.slot() = Some(kept.guard(ReusableDriver {
        claim: claim.clone(),
        ..reusable(&driver)
    }));

    let reused = handover
        .reuse(
            Path::new("/b.xctestrun"),
            Path::new("/log"),
            &SecretRedaction::none(),
        )
        .await;

    assert!(reused.is_none());
    assert_eq!(*claim.0.lock().unwrap(), ["ending", "continuing"]);
}

#[tokio::test]
async fn a_failed_preparation_doesnt_wear_the_driver_out() {
    let (kept, locale) = (KeptDrivers::default(), DeviceLocale::default());
    let driver = Arc::default();
    kept.keep(reusable(&driver)).await;

    for _ in 0..KeptDrivers::MAX_USES {
        let handover = Handover::new(&kept, true, &locale);
        assert!(handover.take(&DeviceId::new(DEVICE)).await.is_some());
        handover.give_back(None).await;
    }

    assert_eq!(stops(&driver), 0);
    assert!(is_handed_over(&kept, true, "en_US").await);
}
