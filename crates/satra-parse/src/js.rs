use std::fmt;

use serde::Serialize;
use serde_json::{Number, Value};
use thiserror::Error;

use crate::{
    go_compat::strconv::{atoi, float_to_int},
    habari,
    scanner_utils::{
        build_advanced_query, build_part_query, build_search_query, build_season_query,
        build_smart_search_titles, compare_titles, extract_part_number, extract_season_number,
        extract_year, find_best_match, get_significant_tokens, normalize_title, sanitize_query,
    },
};

const SCANNER_UTILS_EXCEPTION: &str = "selection is nil";
const MAX_FIXED_NOTATION_EXPONENT: i32 = 21;
const MIN_FIXED_NOTATION_EXPONENT: i32 = -6;
const I64_MAGNITUDE_LIMIT: f64 = 9_223_372_036_854_775_808.0;

const HABARI_FUNCTIONS: [(&str, Function); 1] = [("parse", Function::Parse)];
const SCANNER_UTILS_FUNCTIONS: [(&str, Function); 13] = [
    ("normalizeTitle", Function::NormalizeTitle),
    ("extractPartNumber", Function::ExtractPartNumber),
    ("extractSeasonNumber", Function::ExtractSeasonNumber),
    ("extractYear", Function::ExtractYear),
    ("compareTitles", Function::CompareTitles),
    ("findBestMatch", Function::FindBestMatch),
    ("getSignificantTokens", Function::GetSignificantTokens),
    ("buildSearchQuery", Function::BuildSearchQuery),
    ("buildAdvancedQuery", Function::BuildAdvancedQuery),
    ("sanitizeQuery", Function::SanitizeQuery),
    ("buildSeasonQuery", Function::BuildSeasonQuery),
    ("buildPartQuery", Function::BuildPartQuery),
    ("buildSmartSearchTitles", Function::BuildSmartSearchTitles),
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Namespace {
    Habari,
    ScannerUtils,
}

impl Namespace {
    pub const fn global_name(self) -> &'static str {
        match self {
            Self::Habari => "$habari",
            Self::ScannerUtils => "$scannerUtils",
        }
    }

    pub fn function_names(self) -> impl Iterator<Item = &'static str> {
        self.functions().iter().map(|&(name, _)| name)
    }

    fn functions(self) -> &'static [(&'static str, Function)] {
        match self {
            Self::Habari => &HABARI_FUNCTIONS,
            Self::ScannerUtils => &SCANNER_UTILS_FUNCTIONS,
        }
    }
}

impl fmt::Display for Namespace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.global_name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentKind {
    String,
    Array,
    Integer,
}

impl fmt::Display for ArgumentKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::String => "a string",
            Self::Array => "an array",
            Self::Integer => "an integer",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum CallError {
    #[error("{namespace} has no function named {name:?}")]
    UnknownFunction { namespace: Namespace, name: String },
    #[error("{function} requires an argument at index {index}")]
    MissingArgument {
        function: &'static str,
        index: usize,
    },
    #[error("argument {index} of {function} is not {expected}")]
    InvalidArgument {
        function: &'static str,
        index: usize,
        expected: ArgumentKind,
    },
}

impl CallError {
    pub fn js_exception(&self) -> JsException {
        match self {
            Self::UnknownFunction { name, .. } => JsException::TypeError {
                message: format!("Object has no member '{name}'"),
            },
            Self::MissingArgument { .. } | Self::InvalidArgument { .. } => {
                JsException::String(SCANNER_UTILS_EXCEPTION.to_owned())
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsException {
    String(String),
    TypeError { message: String },
}

#[derive(Clone, Copy, Debug)]
enum Function {
    Parse,
    NormalizeTitle,
    ExtractPartNumber,
    ExtractSeasonNumber,
    ExtractYear,
    CompareTitles,
    FindBestMatch,
    GetSignificantTokens,
    BuildSearchQuery,
    BuildAdvancedQuery,
    SanitizeQuery,
    BuildSeasonQuery,
    BuildPartQuery,
    BuildSmartSearchTitles,
}

impl Function {
    const fn required_arguments(self) -> usize {
        match self {
            Self::Parse => 0,
            Self::CompareTitles
            | Self::FindBestMatch
            | Self::BuildSeasonQuery
            | Self::BuildPartQuery => 2,
            Self::NormalizeTitle
            | Self::ExtractPartNumber
            | Self::ExtractSeasonNumber
            | Self::ExtractYear
            | Self::GetSignificantTokens
            | Self::BuildSearchQuery
            | Self::BuildAdvancedQuery
            | Self::SanitizeQuery
            | Self::BuildSmartSearchTitles => 1,
        }
    }
}

pub fn call_js(namespace: Namespace, function: &str, args: &[Value]) -> Result<Value, CallError> {
    let Some(&(name, target)) = namespace
        .functions()
        .iter()
        .find(|&&(name, _)| name == function)
    else {
        return Err(CallError::UnknownFunction {
            namespace,
            name: function.to_owned(),
        });
    };

    let arguments = Arguments::new(name, args, target.required_arguments())?;

    invoke(target, &arguments)
}

fn invoke(function: Function, arguments: &Arguments<'_>) -> Result<Value, CallError> {
    Ok(match function {
        Function::Parse => to_json(&habari::parse(&arguments.coerced_string(0))),
        Function::NormalizeTitle => to_json(&normalize_title(arguments.string(0)?)),
        Function::ExtractPartNumber => Value::from(extract_part_number(arguments.string(0)?)),
        Function::ExtractSeasonNumber => Value::from(extract_season_number(arguments.string(0)?)),
        Function::ExtractYear => Value::from(extract_year(arguments.string(0)?)),
        Function::CompareTitles => {
            js_number(compare_titles(arguments.string(0)?, arguments.string(1)?))
        }
        Function::FindBestMatch => {
            let target = arguments.string(0)?;
            let candidates = arguments.strings(1)?;

            Value::from(find_best_match(target, &candidates).unwrap_or_default())
        }
        Function::GetSignificantTokens => Value::from(get_significant_tokens(arguments.string(0)?)),
        Function::BuildSearchQuery => Value::from(build_search_query(arguments.string(0)?)),
        Function::BuildAdvancedQuery => Value::from(build_advanced_query(&arguments.strings(0)?)),
        Function::SanitizeQuery => Value::from(sanitize_query(arguments.string(0)?)),
        Function::BuildSeasonQuery => Value::from(build_season_query(
            arguments.string(0)?,
            arguments.integer(1)?,
        )),
        Function::BuildPartQuery => Value::from(build_part_query(
            arguments.string(0)?,
            arguments.integer(1)?,
        )),
        Function::BuildSmartSearchTitles => {
            to_json(&build_smart_search_titles(&arguments.strings(0)?))
        }
    })
}

struct Arguments<'a> {
    function: &'static str,
    values: &'a [Value],
}

impl<'a> Arguments<'a> {
    fn new(
        function: &'static str,
        values: &'a [Value],
        required: usize,
    ) -> Result<Self, CallError> {
        if values.len() < required {
            return Err(CallError::MissingArgument {
                function,
                index: values.len(),
            });
        }

        Ok(Self { function, values })
    }

    fn string(&self, index: usize) -> Result<&'a str, CallError> {
        match self.values.get(index) {
            Some(Value::String(text)) => Ok(text),
            _ => Err(self.invalid(index, ArgumentKind::String)),
        }
    }

    fn strings(&self, index: usize) -> Result<Vec<&'a str>, CallError> {
        match self.values.get(index) {
            Some(Value::Array(items)) => Ok(items.iter().filter_map(Value::as_str).collect()),
            _ => Err(self.invalid(index, ArgumentKind::Array)),
        }
    }

    fn integer(&self, index: usize) -> Result<i64, CallError> {
        match self.values.get(index) {
            Some(Value::Number(number)) => Ok(go_int_from_js_number(number)),
            Some(Value::String(text)) => {
                atoi(text).map_err(|_| self.invalid(index, ArgumentKind::Integer))
            }
            _ => Err(self.invalid(index, ArgumentKind::Integer)),
        }
    }

    fn coerced_string(&self, index: usize) -> String {
        match self.values.get(index) {
            None | Some(Value::Null) => String::new(),
            Some(value) => js_to_string(value),
        }
    }

    fn invalid(&self, index: usize, expected: ArgumentKind) -> CallError {
        CallError::InvalidArgument {
            function: self.function,
            index,
            expected,
        }
    }
}

fn to_json<T: Serialize>(value: &T) -> Value {
    match serde_json::to_value(value) {
        Ok(json) => json,
        Err(error) => unreachable!("result types always serialize to JSON: {error}"),
    }
}

fn js_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < I64_MAGNITUDE_LIMIT {
        return Value::from(value as i64);
    }

    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

fn js_number_value(number: &Number) -> f64 {
    number.as_f64().unwrap_or(f64::NAN)
}

fn go_int_from_js_number(number: &Number) -> i64 {
    float_to_int(js_number_value(number))
}

fn js_to_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => js_number_to_string(js_number_value(number)),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                item => js_to_string(item),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn js_number_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }

    let sign = if value < 0.0 { "-" } else { "" };
    let scientific = format!("{:e}", value.abs());
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        unreachable!("exponential formatting always contains an exponent: {scientific}");
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        unreachable!("exponential formatting always has an integer exponent: {scientific}");
    };
    let digits: String = mantissa
        .chars()
        .filter(|&character| character != '.')
        .collect();

    format!("{sign}{}", position_digits(&digits, exponent + 1))
}

fn position_digits(digits: &str, point: i32) -> String {
    let count = digits.len() as i32;

    if count <= point && point <= MAX_FIXED_NOTATION_EXPONENT {
        let zeros = "0".repeat((point - count) as usize);

        return format!("{digits}{zeros}");
    }
    if 0 < point && point <= MAX_FIXED_NOTATION_EXPONENT {
        let (whole, fraction) = digits.split_at(point as usize);

        return format!("{whole}.{fraction}");
    }
    if MIN_FIXED_NOTATION_EXPONENT < point && point <= 0 {
        let zeros = "0".repeat(point.unsigned_abs() as usize);

        return format!("0.{zeros}{digits}");
    }

    let exponent = point - 1;
    let exponent_sign = if exponent < 0 { "-" } else { "+" };
    let exponent = exponent.unsigned_abs();
    let (first, rest) = digits.split_at(1);
    if rest.is_empty() {
        format!("{first}e{exponent_sign}{exponent}")
    } else {
        format!("{first}.{rest}e{exponent_sign}{exponent}")
    }
}
