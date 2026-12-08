use std::collections::BTreeMap;
use std::env;
use std::process;

use chrono::{Datelike, Days, NaiveDate, TimeZone, Timelike, Utc, Weekday};
use chrono_tz::Europe::Paris;
use serde::Serialize;
use tempo_rs::{Tempo, TempoColor};

#[derive(Debug, Default, Clone, Copy, Serialize)]
struct ColorCounts {
    blue: u32,
    white: u32,
    red: u32,
}

impl ColorCounts {
    fn inc(&mut self, color: TempoColor) {
        match color {
            TempoColor::Blue => self.blue += 1,
            TempoColor::White => self.white += 1,
            TempoColor::Red => self.red += 1,
        }
    }

    fn saturating_sub(&self, other: &Self) -> Self {
        Self {
            blue: self.blue.saturating_sub(other.blue),
            white: self.white.saturating_sub(other.white),
            red: self.red.saturating_sub(other.red),
        }
    }
}

#[derive(Debug, Serialize)]
struct DayInfo {
    date: String,
    weekday_fr: String,
    date_fr: String,
    color: Option<TempoColor>,
    color_fr: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    published: Option<bool>,
}

#[derive(Debug, Serialize)]
struct SeasonInfo {
    label: String,
    start_date: String,
    end_date: String,
    quota: ColorCounts,
    used_through_today: ColorCounts,
    remaining_from_tomorrow: ColorCounts,
    remaining_after_tomorrow: ColorCounts,
}

#[derive(Debug, Serialize)]
struct TempoJsonOutput {
    now_paris: String,
    period: &'static str,
    period_label: &'static str,
    billing_day: DayInfo,
    today: DayInfo,
    tomorrow: DayInfo,
    season: SeasonInfo,
}

fn weekday_fr(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "lundi",
        Weekday::Tue => "mardi",
        Weekday::Wed => "mercredi",
        Weekday::Thu => "jeudi",
        Weekday::Fri => "vendredi",
        Weekday::Sat => "samedi",
        Weekday::Sun => "dimanche",
    }
}

fn month_fr(m: u32) -> &'static str {
    match m {
        1 => "janvier",
        2 => "février",
        3 => "mars",
        4 => "avril",
        5 => "mai",
        6 => "juin",
        7 => "juillet",
        8 => "août",
        9 => "septembre",
        10 => "octobre",
        11 => "novembre",
        12 => "décembre",
        _ => "",
    }
}

fn format_date_fr(d: NaiveDate) -> String {
    format!(
        "{} {} {} {}",
        weekday_fr(d.weekday()),
        d.day(),
        month_fr(d.month()),
        d.year()
    )
}

fn build_day_info(d: NaiveDate, color: Option<TempoColor>, published: Option<bool>) -> DayInfo {
    DayInfo {
        date: d.format("%Y-%m-%d").to_string(),
        weekday_fr: weekday_fr(d.weekday()).to_string(),
        date_fr: format_date_fr(d),
        color,
        color_fr: color
            .map(|c| c.french_name().to_string())
            .unwrap_or_else(|| "Non défini".to_string()),
        published,
    }
}

fn season_bounds(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let start_year = if today.month() >= 9 {
        today.year()
    } else {
        today.year() - 1
    };
    let start = NaiveDate::from_ymd_opt(start_year, 9, 1).expect("valid season start");
    let end = NaiveDate::from_ymd_opt(start_year + 1, 8, 31).expect("valid season end");
    (start, end)
}

fn paris_midnight_utc(d: NaiveDate) -> chrono::DateTime<Utc> {
    let naive = d.and_hms_opt(0, 0, 0).expect("valid midnight");
    Paris
        .from_local_datetime(&naive)
        .earliest()
        .expect("valid Paris midnight")
        .with_timezone(&Utc)
}

fn print_usage() {
    eprintln!("Usage: tempo [--json] [--credentials <file> | <file>]");
    eprintln!("Credentials can also be supplied via TEMPO_API_CREDENTIALS (base64) or TEMPO_CREDENTIALS_FILE.");
}

async fn authorize_from_cli(cred_file: Option<String>) -> Result<Tempo, tempo_rs::ApiError> {
    if let Some(path) = cred_file {
        return tempo_rs::authorize_with_file(path).await;
    }
    if let Ok(raw) = env::var("TEMPO_API_CREDENTIALS") {
        if !raw.trim().is_empty() {
            return tempo_rs::authorize_with_base64(&raw).await;
        }
    }
    if let Ok(path) = env::var("TEMPO_CREDENTIALS_FILE") {
        if !path.trim().is_empty() {
            return tempo_rs::authorize_with_file(path).await;
        }
    }
    eprintln!("Error: missing RTE credentials (pass <file>, --credentials <file>, TEMPO_API_CREDENTIALS, or TEMPO_CREDENTIALS_FILE)");
    process::exit(2);
}

#[tokio::main]
async fn main() {
    let mut json_mode = false;
    let mut cred_file: Option<String> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return;
            }
            "--json" => json_mode = true,
            "--credentials" => {
                cred_file = Some(args.next().unwrap_or_else(|| {
                    eprintln!("Error: --credentials requires a file path");
                    process::exit(2);
                }));
            }
            other if !other.starts_with('-') && cred_file.is_none() => {
                cred_file = Some(other.to_string());
            }
            other => {
                eprintln!("Unknown argument: {other}");
                print_usage();
                process::exit(2);
            }
        }
    }

    let tempo = authorize_from_cli(cred_file).await.unwrap_or_else(|e| {
        eprintln!("Authorization error: {e}");
        process::exit(1);
    });

    let now_paris = Utc::now().with_timezone(&Paris);
    let today_date = now_paris.date_naive();
    let tomorrow_date = today_date.checked_add_days(Days::new(1)).unwrap();
    let yesterday_date = today_date.checked_sub_days(Days::new(1)).unwrap();

    let is_hp = (6..22).contains(&now_paris.hour());
    let period = if is_hp { "HP" } else { "HC" };
    let period_label = if is_hp {
        "Heures Pleines (6h–22h)"
    } else {
        "Heures Creuses (22h–6h)"
    };
    let billing_date = if now_paris.hour() >= 6 {
        today_date
    } else {
        yesterday_date
    };

    let (season_start, season_end) = season_bounds(today_date);
    let total_season_days = ((season_end - season_start).num_days() + 1) as u32;
    let quota = ColorCounts {
        red: 22,
        white: 43,
        blue: total_season_days.saturating_sub(65),
    };

    // Query season history up to tomorrow (clamped to <= 366 days from season_start for RTE API).
    let query_start_date = season_start.min(billing_date);
    let max_end = query_start_date.checked_add_days(Days::new(365)).unwrap();
    let desired_end = tomorrow_date.checked_add_days(Days::new(1)).unwrap();
    let query_end_date = desired_end.min(max_end);

    let season_calendars = tempo
        .calendars(
            Some(paris_midnight_utc(query_start_date)),
            Some(paris_midnight_utc(query_end_date)),
            None,
        )
        .await
        .unwrap_or_else(|e| {
            eprintln!("Failed to fetch Tempo calendars: {e}");
            process::exit(1);
        });

    let mut days: BTreeMap<NaiveDate, TempoColor> = BTreeMap::new();
    for val in season_calendars.unwrap_days_values() {
        days.insert(val.start_date.date_naive(), val.value);
    }

    // Merge next_day() explicitly (returns tomorrow's color once RTE publishes around 10:30 AM).
    if let Ok(next) = tempo.next_day().await {
        for val in next.unwrap_days_values() {
            days.insert(val.start_date.date_naive(), val.value);
        }
    }

    let mut used_through_today = ColorCounts::default();
    let mut used_through_tomorrow = ColorCounts::default();
    for (&d, &color) in &days {
        if d >= season_start && d <= today_date {
            used_through_today.inc(color);
        }
        if d >= season_start && d <= tomorrow_date {
            used_through_tomorrow.inc(color);
        }
    }

    let remaining_from_tomorrow = quota.saturating_sub(&used_through_today);
    let remaining_after_tomorrow = quota.saturating_sub(&used_through_tomorrow);

    let today_color = days.get(&today_date).copied();
    let billing_color = days.get(&billing_date).copied();
    let tomorrow_color = days.get(&tomorrow_date).copied();

    if json_mode {
        let output = TempoJsonOutput {
            now_paris: now_paris.to_rfc3339(),
            period,
            period_label,
            billing_day: build_day_info(billing_date, billing_color, None),
            today: build_day_info(today_date, today_color, None),
            tomorrow: build_day_info(tomorrow_date, tomorrow_color, Some(tomorrow_color.is_some())),
            season: SeasonInfo {
                label: format!("{}-{}", season_start.year(), season_end.year()),
                start_date: season_start.format("%Y-%m-%d").to_string(),
                end_date: season_end.format("%Y-%m-%d").to_string(),
                quota,
                used_through_today,
                remaining_from_tomorrow,
                remaining_after_tomorrow,
            },
        };
        println!("{}", serde_json::to_string_pretty(&output).unwrap());
    } else {
        println!(
            "Aujourd'hui ({}): {}",
            format_date_fr(today_date),
            today_color.map(|c| c.french_name()).unwrap_or("Non défini")
        );
        println!(
            "Tarif en cours ({period_label}, journée Tempo {}): {}",
            format_date_fr(billing_date),
            billing_color.map(|c| c.french_name()).unwrap_or("Non défini")
        );
        println!(
            "Demain ({}): {}",
            format_date_fr(tomorrow_date),
            tomorrow_color.map(|c| c.french_name()).unwrap_or("Non publié")
        );
        println!(
            "Restants saison {}-{} (à partir de demain): {} Rouge / {}, {} Blanc / {}, {} Bleu / {}",
            season_start.year(),
            season_end.year(),
            remaining_from_tomorrow.red,
            quota.red,
            remaining_from_tomorrow.white,
            quota.white,
            remaining_from_tomorrow.blue,
            quota.blue
        );
    }
}
