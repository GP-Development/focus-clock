//! Parser for the JPL Small-Body Database *query* API (`sbdb_query.api`) response.
//!
//! Expected shape: `{"fields":["full_name","a","e","i","om","w","tp"],"data":[["name","a","e",…], …]}` where
//! numbers are strings or JSON numbers and missing values are `null`. Unknown extra fields are ignored; any row that
//! does not validate is skipped (never an error for the whole response).

use crate::policy::{MAX_RECORDS, check_url};
use focus_cosmos::solar::Elements;
use focus_cosmos::{MAX_ONLINE_BODIES, OnlineBody};
use serde_json::Value;

/// Base URL of the one request this crate makes.
pub const QUERY: &str = "https://ssd-api.jpl.nasa.gov/sbdb_query.api?fields=full_name,a,e,i,om,w,tp&sb-kind=c&limit=200";

/// The request URL; checked against the policy before use.
///
/// # Errors
/// Never in practice; the policy test pins this.
pub fn url() -> Result<&'static str, crate::policy::PolicyError> {
    check_url(QUERY)?;
    Ok(QUERY)
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if s.len() <= 32 => s.trim().parse().ok(),
        _ => None,
    }
}

/// Parses a response body into validated bodies (≤ [`MAX_ONLINE_BODIES`]).
///
/// # Errors
/// A message if the text is not JSON of the expected overall shape.
pub fn parse(text: &str) -> Result<Vec<OnlineBody>, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let fields = root
        .get("fields")
        .and_then(Value::as_array)
        .ok_or("missing `fields`")?;
    let idx = |name: &str| fields.iter().position(|f| f.as_str() == Some(name));
    let (Some(n), Some(a), Some(e), Some(i), Some(om), Some(w), Some(tp)) = (
        idx("full_name"),
        idx("a"),
        idx("e"),
        idx("i"),
        idx("om"),
        idx("w"),
        idx("tp"),
    ) else {
        return Err("a required field is missing".to_owned());
    };
    let rows = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or("missing `data`")?;
    let mut out = Vec::new();
    for row in rows.iter().take(MAX_RECORDS) {
        let Some(row) = row.as_array() else { continue };
        let Some(name) = row.get(n).and_then(Value::as_str) else {
            continue;
        };
        let get = |k: usize| row.get(k).and_then(num);
        let (Some(a), Some(e), Some(i), Some(om), Some(w), Some(tp)) =
            (get(a), get(e), get(i), get(om), get(w), get(tp))
        else {
            continue;
        };
        let Some(elements) = Elements::new(a, e, i, om, w, tp) else {
            continue;
        };
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        if name.trim().is_empty() {
            continue;
        }
        out.push(OnlineBody {
            name: name.trim().to_owned(),
            elements,
        });
        if out.len() >= MAX_ONLINE_BODIES {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"signature":{"source":"sample"},"count":4,
        "fields":["full_name","a","e","i","om","w","tp"],
        "data":[["  1P/Halley","17.83","0.967","162.2","58.4","111.3","2446467.4"],
                ["bad/hyperbolic","-5.0","1.2","10","10","10","2450000"],
                ["null/row",null,"0.5","1","1","1","2450000"],
                ["2P/Encke",2.21,0.848,11.8,334.6,186.5,2460000.1]]}"#;

    #[test]
    fn parses_valid_rows_and_skips_invalid_ones() {
        let v = parse(SAMPLE).unwrap();
        let names: Vec<_> = v.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["1P/Halley", "2P/Encke"]);
        assert!((v[0].elements.a_au - 17.83).abs() < 1e-9);
    }

    #[test]
    fn hostile_input_is_an_error_or_empty_never_a_panic() {
        for t in [
            "",
            "null",
            "[]",
            "{}",
            r#"{"fields":[],"data":[]}"#,
            r#"{"fields":["full_name","a","e","i","om","w","tp"],"data":"x"}"#,
            r#"{"fields":["full_name","a","e","i","om","w","tp"],"data":[1,2,[3],[null],[["x"]]]}"#,
            r#"{"fields":["full_name","a","e","i","om","w","tp"],"data":[["n","1e999","0","0","0","0","2450000"]]}"#,
            r#"{"fields":["full_name","a","e","i","om","w","tp"],"data":[["n","NaN","0","0","0","0","2450000"]]}"#,
        ] {
            if let Ok(v) = parse(t) {
                assert!(v.is_empty(), "{t}");
            }
        }
        let deep = "[".repeat(10_000);
        assert!(parse(&deep).is_err());
    }

    #[test]
    fn row_count_and_name_length_are_capped() {
        let rows: Vec<String> = (0..500)
            .map(|k| {
                format!(
                    r#"["{}{k}","3.0","0.5","10","20","30","2460000"]"#,
                    "N".repeat(200)
                )
            })
            .collect();
        let t = format!(
            r#"{{"fields":["full_name","a","e","i","om","w","tp"],"data":[{}]}}"#,
            rows.join(",")
        );
        let v = parse(&t).unwrap();
        assert_eq!(v.len(), MAX_ONLINE_BODIES);
        assert!(v.iter().all(|b| b.name.chars().count() <= 40));
    }

    #[test]
    fn the_query_url_passes_the_policy() {
        assert_eq!(url(), Ok(QUERY));
    }
}
