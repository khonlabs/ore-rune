//! How far the alerts had come as Ore closed, and those the person had put off, kept in the
//! preferences file so that the next launch goes on from there: a reminder gone off meanwhile is
//! told, and none told before is told again.

use jiff::Timestamp;
use ore_calendar::InstanceStart;
use rune::prefs::{FromPrefsValue, ToPrefsValue};
use rune::rune_json::Value;

use super::content::{alert_of, name};
use super::{Alerts, Following, Standing, Told};
use crate::app::prefs::record::{field, object};

/// The alerts as kept. Every time is written as RFC 3339 has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptAlerts {
    /// When the calendars were last looked at.
    looked: String,
    put_off: Vec<KeptPutOff>,
}

/// An alert put off: the name it was posted under, when its occurrence starts
/// ([`InstanceStart::key`]), and when it shows again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct KeptPutOff {
    alert: String,
    start: String,
    until: String,
}

impl Alerts {
    /// The alerts to go on from `kept`.
    pub(crate) fn restored(kept: Option<KeptAlerts>) -> Self {
        let Some(kept) = kept else { return Self::default() };
        let Ok(looked) = kept.looked.parse() else { return Self::default() };
        let told = kept.put_off.iter().filter_map(|put_off| {
            let standing = Standing::PutOff { until: put_off.until.parse().ok()? };
            Some(Told {
                id: alert_of(&put_off.alert)?,
                start: InstanceStart::from_key(&put_off.start)?,
                by: looked,
                standing,
            })
        });
        Self { told: told.collect(), following: Following::Left { looked } }
    }

    /// The alerts as the next launch is to go on from them; none while they are off.
    pub(super) fn kept(&self) -> Option<KeptAlerts> {
        let looked: Timestamp = match self.following {
            Following::Off => return None,
            Following::Left { looked } | Following::On { looked, .. } => looked,
        };
        let put_off = self.told.iter().filter_map(|told| match told.standing {
            Standing::Showing => None,
            Standing::PutOff { until } => {
                Some(KeptPutOff { alert: name(&told.id), start: told.start.key(), until: until.to_string() })
            }
        });
        Some(KeptAlerts { looked: looked.to_string(), put_off: put_off.collect() })
    }
}

impl ToPrefsValue for KeptAlerts {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([("looked", &self.looked), ("put_off", &self.put_off)])
    }
}

impl FromPrefsValue for KeptAlerts {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self { looked: field(value, "looked")?, put_off: field(value, "put_off")? })
    }
}

impl ToPrefsValue for KeptPutOff {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([("alert", &self.alert), ("start", &self.start), ("until", &self.until)])
    }
}

impl FromPrefsValue for KeptPutOff {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self { alert: field(value, "alert")?, start: field(value, "start")?, until: field(value, "until")? })
    }
}
