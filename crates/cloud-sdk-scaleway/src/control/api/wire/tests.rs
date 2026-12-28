use super::super::schema::Sealed;
use super::*;
use crate::wire::json::decode;

define::model! { Conditions, "Fixture", &[], &[], false;
    CSV: Array<Text> = ("csv", Query, false, Rule::new(Kind::Csv), "comma joined");
    REPEAT: Array<Text> = ("repeat", Query, false, Rule::new(Kind::List(&Rule::new(Kind::String))), "repeated");
    OPEN: Dictionary<Structured> = ("args", Body, false, Rule::new(Kind::Map(&Rule::new(Kind::Structured))), "reviewed JSON values");
}

#[test]
fn commas_and_repeated_parameters_have_distinct_wire_forms() -> Result<()> {
    let record = Record::empty()
        .with(Conditions::CSV, &["first and", "a&b"])?
        .with(Conditions::REPEAT, &["first and", "a&b"])?;
    let fields = Conditions::definition();
    validation::request(fields, &record.values)?;
    let data = Storage::encode(
        ("/test", Locality::Global, fields, &record.values[..]),
        512,
        target,
    )?;
    assert_eq!(
        data.0,
        b"/test?csv=first%20and%2Ca%26b&repeat=first%20and&repeat=a%26b"
    );
    for invalid in ["", "a,b", "a\nb"] {
        let values = [invalid];
        let single = Record::empty().with(Conditions::CSV, &values)?;
        assert_eq!(
            validation::request(fields, &single.values),
            Err(ContractError::Value)
        );
    }
    Ok(())
}

#[test]
fn structured_values_cannot_reset_the_depth_or_length_budget() -> Result<()> {
    let fields = Conditions::definition();
    let value = decode(br#"{"message":"quoted\"input","value":-123.4}"#, 256)?;
    let valid = [("a", &value)];
    let record = Record::empty().with(Conditions::OPEN, &valid)?;
    validation::request(fields, &record.values)?;
    let body = Storage::encode((fields, &record.values[..]), 512, object)?;
    assert_eq!(
        body.0,
        br#"{"args":{"a":{"message":"quoted\"input","value":-123.4}}}"#
    );
    let nested = alloc::format!("{}0{}", "[".repeat(31), "]".repeat(31));
    let value = decode(nested.as_bytes(), 256)?;
    let invalid = [("a", &value)];
    let record = Record::empty().with(Conditions::OPEN, &invalid)?;
    assert_eq!(
        validation::request(fields, &record.values),
        Err(ContractError::Limit)
    );
    let large = alloc::format!("[{}0]", "0,".repeat(8191));
    let value = decode(large.as_bytes(), 65536)?;
    let repeated = [("a", &value), ("b", &value), ("c", &value), ("d", &value)];
    let record = Record::empty().with(Conditions::OPEN, &repeated)?;
    assert_eq!(
        validation::request(fields, &record.values),
        Err(ContractError::Limit)
    );
    Ok(())
}
