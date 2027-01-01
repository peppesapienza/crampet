//! The system services a simulator goes without (D84): launchd's jobs, turned off in the file the
//! simulator's own launchd reads as it boots.
//!
//! The method and the lists are simslim's (<https://github.com/MobAI-App/simslim>, v0.17.0; MIT,
//! `simslim/LICENSE`).
//! The file is an undocumented detail of `CoreSimulator`, so what's really off is read back from the
//! booted simulator, and a run goes on with the services it couldn't turn off.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};

use crampet_device::{DeviceId, DeviceState, OsVersion};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, SystemService};

use super::SimctlLifecycle;

/// A service's launchd jobs, without `com.apple.`. A job two services share stays on while either
/// is on.
///
/// Never in here, as turning them off harms more than it helps: `gamed` (each `XCUITest` launch
/// takes 10 s longer), `assistantd` (Spotlight's app leaks memory) and `sharingd` (share sheets).
#[expect(clippy::too_many_lines, reason = "one list per service")]
fn jobs(service: SystemService) -> &'static [&'static str] {
    match service {
        SystemService::Widgets => &["PosterBoard", "chronod", "liveactivitiesd", "navd"],
        SystemService::Siri => &[
            "assistant_cdmd",
            "assistant_service",
            "siriactionsd",
            "siriinferenced",
            "siriknowledged",
            "sirittsd",
            "siri.context.service",
            "siri.acousticsignature",
            "corespeechd",
            "voiced",
            "voicebankingd",
            "speechmodeltrainingd",
            "intelligenceplatformd",
            "intelligencecontextd",
            "intelligenceflowd",
            "intelligencetasksd",
            "generativeexperiencesd",
            "knowledgeconstructiond",
            "naturallanguaged",
            "textunderstandingd",
            "modelcatalogd",
            "modelmanagerd",
            "mlhostd",
            "mlruntimed",
            "suggestd",
            "parsecd",
            "parsec-fbf",
            "proactiveeventtrackerd",
        ],
        SystemService::Spotlight => &[
            "searchd",
            "searchtoold",
            "spotlightknowledged",
            "spotlightknowledged.updater",
            "corespotlightservice",
        ],
        SystemService::Icloud => &[
            "appleaccountd",
            "appleaccounttransparencyd",
            "appleidsetupd",
            "akd",
            "amsaccountsd",
            "amsengagementd",
            "amsondevicestoraged",
            "cloudd",
            "cloudphotod",
            "ckdiscretionaryd",
            "cloudsettingssyncagent",
            "bird",
            "syncdefaultsd",
            "cdpd",
            "sosd",
            "SecureBackupDaemon",
            "TrustedPeersHelper",
            "protectedcloudstorage.protectedcloudkeysyncing",
            "icloudmailagent",
            "icloudsubscriptionoptimizerd",
            "communicationtrustd",
        ],
        SystemService::Push => &["apsd"],
        SystemService::Store => &[
            "appstored",
            "appstorecomponentsd",
            "itunescloudd",
            "itunesstored",
            "storekitd",
            "amsaccountsd",
            "amsengagementd",
            "amsondevicestoraged",
            "passd",
            "financed",
            "videosubscriptionsd",
            "assetsubscriptiond",
            "musicd",
            "merchantd",
        ],
        SystemService::Contacts => &[
            "email.maild",
            "exchangesyncd",
            "dataaccess.dataaccessd",
            "calaccessd",
            "remindd",
            "contactsd",
            "contacts.postersyncd",
            "peopled",
        ],
        SystemService::Web => &[
            "SafariBookmarksSyncAgent",
            "Safari.History",
            "Safari.passwordbreachd",
            "Safari.SafeBrowsing.Service",
            "safarifetcherd",
            "WebBookmarks.webbookmarksd",
            "webkit.adattributiond",
            "webkit.webpushd",
            "webprivacyd",
            "swcd",
        ],
        SystemService::ScreenTime => &[
            "familycircled",
            "FamilyControlsAgent",
            "familynotification",
            "askpermissiond",
            "asktod",
            "ScreenTimeAgent",
            "ScreenTimeSettingsAgent",
            "UsageTrackingAgent",
        ],
        SystemService::Health => &[
            "healthd",
            "healthappd",
            "healthcontentd",
            "healtheventsd",
            "healthrecordsd",
            "finhealthd",
            "homed",
            "homeeventsd",
            "fitcore",
            "fitcore.session",
            "fitnesscoachingd",
            "fitnessintelligenced",
            "activityawardsd",
            "activitysharingd",
        ],
        SystemService::Photos => &[
            "photoanalysisd",
            "photosface",
            "mediaanalysisd",
            "mediaanalysisd.service",
            "mediastream.mstreamd",
            "medialibraryd",
            "assetsd",
            "assetsd.nebulad",
        ],
        SystemService::Maps => &[
            "newsd",
            "weatherd",
            "Maps.mapssyncd",
            "Maps.mapspushd",
            "Maps.geocorrectiond",
            "maps.destinationd",
            "MapKit.SnapshotService",
            "jetpackassetd",
            "tipsd",
            "gamesaved",
            "GameController.gamecontrollerd",
        ],
        SystemService::Messages => &[
            "identityservicesd",
            "ids_simd",
            "imautomatichistorydeletionagent",
            "imcore.imtransferagent",
            "imdpersistence.IMDPersistenceAgent",
            "facetimemessagestored",
            "telephonyutilities.callservicesd",
        ],
        SystemService::Nearby => &[
            "rapportd",
            "companiond",
            "carkitd",
            "wcd",
            "tvremoted",
            "avatarsd",
            "stickersd",
            "sociallayerd",
            "announced",
            "navd",
            "findmy.findmylocated",
        ],
        SystemService::Diagnostics => &[
            "ap.adprivacyd",
            "ap.promotedcontentd",
            "diagnosticextensionsd",
            "feedbackd",
            "rtcreportingd",
            "securityuploadd",
            "geoanalyticsd",
            "triald",
            "followupd",
            "purplebuddy.budd",
            "devicecheckd",
        ],
        SystemService::Management => &[
            "remotemanagementd",
            "RemoteManagementAgent",
            "managedassetsd",
        ],
        SystemService::Other => &[
            "coreidvd",
            "businessservicesd",
            "deviceaccessd",
            "replicatord",
            "linkd",
            "ind",
            "storagedatad",
            "StatusKitAgent",
            "countryd",
            "mobileassetd",
            "managedconfiguration.passcodenagd",
            "accessibility.axassetsd",
            "ClipServices.clipserviced",
        ],
    }
}

/// The jobs to turn off for `services` to be off.
fn jobs_off(services: &BTreeSet<SystemService>) -> BTreeSet<&'static str> {
    let of = |is_off: bool| {
        SystemService::ALL
            .iter()
            .filter(move |service| services.contains(service) == is_off)
            .flat_map(|service| jobs(*service).iter().copied())
    };
    let needed: BTreeSet<&str> = of(false).collect();
    of(true).filter(|job| !needed.contains(job)).collect()
}

/// The services that are off when the jobs `off` are.
fn services_off(off: &BTreeSet<String>) -> BTreeSet<SystemService> {
    let are_off = |jobs: BTreeSet<&str>| jobs.iter().all(|job| off.contains(*job));
    let services = SystemService::ALL.iter().copied();
    services
        .filter(|service| are_off(jobs_off(&BTreeSet::from([*service]))))
        .collect()
}

const PREFIX: &str = "com.apple.";

/// launchd's overrides: whether each job is off. It keeps entries of its own in there.
type Overrides = plist::Dictionary;

impl SimctlLifecycle {
    /// Has the simulator go without `services`, with the others on, shutting it down first if it's
    /// running otherwise: launchd reads them as it starts. A simulator that can't be told to stays
    /// as it is. Returns whether it's still booted. Its claim must be held: another session may
    /// have booted it or changed its services until then.
    pub(super) async fn turn_off(
        &self,
        services: &BTreeSet<SystemService>,
        id: &DeviceId,
    ) -> Result<bool, CrampetError> {
        let devices = self.list_devices(true).await?;
        let Some(device) = devices.iter().find(|device| &device.id == id) else {
            return Err(CrampetError::new(
                Code::DeviceNotFound,
                format!("The simulator {id} was deleted"),
            ));
        };
        let is_booted = device.state == DeviceState::Booted;
        // Older ones forget the overrides when they shut down (simslim).
        if device.os_version < OsVersion::new(vec![18, 5]) {
            tracing::warn!(os = %device.os_version, "services stay on: they need iOS 18.5");
            return Ok(is_booted);
        }
        let file = self.overrides_file(id);
        let change = match change(&file, services) {
            Ok(Some(overrides)) => overrides,
            Ok(None) => return Ok(is_booted),
            Err(error) => {
                tracing::warn!(file = %file.display(), %error, "services stay as they are");
                return Ok(is_booted);
            }
        };
        if device.state != DeviceState::Shutdown {
            self.shut_down_fully(id).await?;
        }
        if let Err(error) = write(&change, &file) {
            tracing::warn!(file = %file.display(), %error, "services stay as they are");
        }
        Ok(false)
    }

    /// The services the booted simulator is without, as its launchd says; `wanted` when launchd
    /// doesn't answer, which is no reason to fail a run.
    pub(super) async fn really_off(
        &self,
        wanted: &BTreeSet<SystemService>,
        id: &DeviceId,
    ) -> BTreeSet<SystemService> {
        let arguments = [
            "spawn",
            id.as_str(),
            "launchctl",
            "print-disabled",
            "system",
        ];
        let off = match self.simctl(&arguments).await {
            Ok(output) => services_off(&disabled_jobs(&output.stdout_text())),
            Err(error) => {
                tracing::warn!(udid = %id, %error, "can't check which services are off");
                return wanted.clone();
            }
        };
        let on: Vec<&str> = wanted.difference(&off).map(|s| s.as_str()).collect();
        if !on.is_empty() {
            tracing::warn!(udid = %id, services = on.join(" "), "the simulator kept services on");
        }
        off
    }

    fn overrides_file(&self, id: &DeviceId) -> PathBuf {
        self.overrides_directory
            .join(format!("com.apple.CoreSimulator.SimDevice.{id}"))
            .join("disabled.plist")
    }
}

/// `file`'s overrides with `services` off and Crampet's other ones on; `None` when they're so
/// already. A file that isn't a plist is replaced.
fn change(
    file: &Path,
    services: &BTreeSet<SystemService>,
) -> Result<Option<Overrides>, plist::Error> {
    let before = match plist::Value::from_file(file) {
        Ok(overrides) => overrides.into_dictionary().unwrap_or_default(),
        Err(error)
            if error
                .as_io()
                .is_none_or(|e| e.kind() == ErrorKind::NotFound) =>
        {
            Overrides::new()
        }
        Err(error) => return Err(error),
    };
    let off = jobs_off(services);
    let mut after = before.clone();
    for job in SystemService::ALL.iter().flat_map(|s| jobs(*s)) {
        let label = format!("{PREFIX}{job}");
        if off.contains(job) {
            after.insert(label, true.into());
        } else if let Some(is_off) = after.get_mut(&label) {
            *is_off = false.into();
        }
    }
    Ok((after != before).then_some(after))
}

/// Renamed into place, so an interrupted write leaves the file as it was.
fn write(overrides: &Overrides, file: &Path) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        // As CoreSimulator makes it, when the simulator has never booted.
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    let new = file.with_extension("plist.crampet");
    plist::Value::Dictionary(overrides.clone())
        .to_file_xml(&new)
        .map_err(|error| error.into_io().unwrap_or_else(io::Error::other))?;
    fs::rename(&new, file)
}

/// `launchctl print-disabled`: a `"com.apple.newsd" => disabled` line for each, `true` on older
/// systems.
fn disabled_jobs(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.split_once(" => "))
        .filter(|(_, state)| matches!(state.trim(), "disabled" | "true"))
        .filter_map(|(label, _)| label.trim().trim_matches('"').strip_prefix(PREFIX))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_that_do_harm_when_off_stay_on() {
        // Given every service
        let all: BTreeSet<SystemService> = SystemService::ALL.iter().copied().collect();

        // When their jobs to turn off are listed
        let off = jobs_off(&all);

        // Then the ones an app needs aren't among them
        assert_eq!(off.len(), 173, "simslim 0.17.0's list");
        for job in ["gamed", "assistantd", "sharingd"] {
            assert!(!off.contains(job), "{job}");
        }
    }

    #[test]
    fn a_shared_job_stays_on_while_either_service_is() {
        // Given a job two services share
        let shared = "navd";
        let mut off = BTreeSet::from([SystemService::Widgets]);

        // When / Then with one of them off, it stays on
        assert!(!jobs_off(&off).contains(shared));

        // When / Then with both off, it goes
        off.insert(SystemService::Nearby);
        assert!(jobs_off(&off).contains(shared));
    }

    #[test]
    fn the_services_off_are_read_back_from_their_jobs() {
        // Given each service alone, and all of them
        let services = SystemService::ALL.iter().copied();
        let each = services.map(|service| BTreeSet::from([service]));
        for set in each.chain([SystemService::ALL.iter().copied().collect()]) {
            assert!(!jobs_off(&set).is_empty(), "{set:?} has a job of its own");
            let jobs = jobs_off(&set).into_iter().map(str::to_owned).collect();

            // When / Then its jobs read back as it
            assert_eq!(services_off(&jobs), set);
        }

        // When / Then no job is no service
        assert!(services_off(&BTreeSet::new()).is_empty());
    }

    #[test]
    fn reads_what_launchctl_says_is_off() {
        // Given launchctl's output, in both spellings of off
        let text = "\tdisabled services = {\n\t\t\"com.apple.newsd\" => disabled\n\
                    \t\t\"com.apple.apsd\" => enabled\n\t\t\"com.apple.tipsd\" => true\n\t}\n";

        // When it's read
        let off = disabled_jobs(text);

        // Then only the disabled ones are off
        assert_eq!(
            off,
            BTreeSet::from(["newsd".to_owned(), "tipsd".to_owned()])
        );
    }
}
