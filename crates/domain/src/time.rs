//! 统一时间层（口径 A / TIME-A）：
//! - 数据库存储与内部计算继续使用 `DateTime<Utc>`；
//! - API JSON 时间点序列化统一为固定秒精度北京时间 RFC3339（`YYYY-MM-DDTHH:mm:ss+08:00`）；
//! - 展示与导出时刻标签统一为北京时间 `YYYY-MM-DD HH:mm:ss`；
//! - 反序列化沿用 chrono 原生 `DateTime<Utc>`（同时接受 `Z`、`+08:00` 及其他合法 RFC3339 偏移）。

use chrono::{DateTime, FixedOffset, Utc};
use serde::Serializer;

pub const BEIJING_OFFSET_SECONDS: i32 = 8 * 3600;

pub fn beijing_offset() -> FixedOffset {
    FixedOffset::east_opt(BEIJING_OFFSET_SECONDS).expect("valid +08:00 offset")
}

pub fn to_beijing(ts: DateTime<Utc>) -> DateTime<FixedOffset> {
    ts.with_timezone(&beijing_offset())
}

pub fn format_iso8601_beijing(ts: DateTime<Utc>) -> String {
    to_beijing(ts).to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

pub fn format_beijing_datetime(ts: DateTime<Utc>) -> String {
    to_beijing(ts).format("%Y-%m-%d %H:%M:%S").to_string()
}

pub mod serde_beijing {
    use super::*;

    pub fn serialize<S>(value: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&format_iso8601_beijing(*value))
    }
}

pub mod serde_beijing_opt {
    use super::*;

    pub fn serialize<S>(value: &Option<DateTime<Utc>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(ts) => serializer.serialize_str(&format_iso8601_beijing(*ts)),
            None => serializer.serialize_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde::{Deserialize, Serialize};
    use serde_json::{json, Value};

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, s).unwrap()
    }

    #[test]
    fn iso_and_display_match_beijing_clock() {
        let ts = utc(2026, 12, 29, 3, 1, 5);
        assert_eq!(format_iso8601_beijing(ts), "2026-12-29T11:01:05+08:00");
        assert_eq!(format_beijing_datetime(ts), "2026-12-29 11:01:05");
    }

    #[test]
    fn cross_day_month_end_year_end_and_leap_day_boundaries() {
        let cases = [
            // UTC 15:59:59 仍在当天北京 23:59:59
            (
                utc(2026, 12, 28, 15, 59, 59),
                "2026-12-28T23:59:59+08:00",
                "2026-12-28 23:59:59",
            ),
            // UTC 16:00:00 跨到北京次日 00:00:00（不是 24 点）
            (
                utc(2026, 12, 28, 16, 0, 0),
                "2026-12-29T00:00:00+08:00",
                "2026-12-29 00:00:00",
            ),
            // 月末跨月
            (
                utc(2026, 1, 31, 16, 0, 0),
                "2026-02-01T00:00:00+08:00",
                "2026-02-01 00:00:00",
            ),
            // 跨年
            (
                utc(2026, 12, 31, 16, 0, 0),
                "2027-01-01T00:00:00+08:00",
                "2027-01-01 00:00:00",
            ),
            // 闰年 2 月 29 日
            (
                utc(2028, 2, 28, 16, 0, 0),
                "2028-02-29T00:00:00+08:00",
                "2028-02-29 00:00:00",
            ),
            // 非闰年直接进 3 月 1 日
            (
                utc(2027, 2, 28, 16, 0, 0),
                "2027-03-01T00:00:00+08:00",
                "2027-03-01 00:00:00",
            ),
            // 月末 23:59:59 与下月 00:00:00 一秒之差
            (
                utc(2026, 12, 31, 15, 59, 59),
                "2026-12-31T23:59:59+08:00",
                "2026-12-31 23:59:59",
            ),
        ];
        for (ts, iso, display) in cases {
            assert_eq!(format_iso8601_beijing(ts), iso);
            assert_eq!(format_beijing_datetime(ts), display);
            let parsed: DateTime<Utc> = iso.parse().expect("valid RFC3339");
            assert_eq!(parsed, ts, "round trip must preserve UTC instant");
        }
    }

    #[test]
    fn milliseconds_are_truncated_and_not_emitted() {
        let ts = utc(2026, 12, 29, 3, 1, 5) + chrono::Duration::microseconds(987_654);
        assert_eq!(format_iso8601_beijing(ts), "2026-12-29T11:01:05+08:00");
        assert_eq!(format_beijing_datetime(ts), "2026-12-29 11:01:05");
    }

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct SampleDto {
        #[serde(serialize_with = "serde_beijing::serialize")]
        created_at: DateTime<Utc>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "serde_beijing_opt::serialize"
        )]
        optional_hidden: Option<DateTime<Utc>>,
        #[serde(default, serialize_with = "serde_beijing_opt::serialize")]
        optional_null: Option<DateTime<Utc>>,
        untouched_marker: i64,
    }

    #[test]
    fn serde_attributes_preserve_skip_and_null_and_accept_z_or_offset_on_read() {
        let dto = SampleDto {
            created_at: utc(2026, 12, 29, 3, 1, 5),
            optional_hidden: None,
            optional_null: None,
            untouched_marker: 1_767_000_000,
        };
        let value: Value = serde_json::to_value(&dto).unwrap();
        assert_eq!(value["created_at"], json!("2026-12-29T11:01:05+08:00"));
        assert!(
            value.get("optional_hidden").is_none(),
            "skip_serializing_if must still omit"
        );
        assert_eq!(value["optional_null"], Value::Null);

        // 反序列化兼容客户端旧 UTC Z、新 +08:00 及其他偏移
        for raw in [
            "2026-12-29T03:01:05Z",
            "2026-12-29T11:01:05+08:00",
            "2026-12-29T05:01:05+02:00",
        ] {
            let parsed: SampleDto = serde_json::from_value(json!({
                "created_at": raw,
                "optional_hidden": raw,
                "optional_null": null,
                "untouched_marker": 1_767_000_000
            }))
            .unwrap();
            assert_eq!(parsed.created_at, dto.created_at);
            assert_eq!(parsed.optional_hidden, Some(dto.created_at));
            assert_eq!(parsed.optional_null, None);
        }
    }
}
