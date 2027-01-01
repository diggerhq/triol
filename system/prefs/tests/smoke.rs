mod common;
use common::*;
use tirol_prefs::Value;

#[test]
fn boots_and_tears_down() {
    let mut w = World::new(2);
    w.client(0, |c, p| {
        cf::set_app_value(c, p, "k", Some(Value::Int(1)), "com.example.a");
        assert!(cf::app_synchronize(c, p, "com.example.a"));
    });
    let v = w.client(1, |c, p| cf::copy_app_value(c, p, "k", "com.example.a"));
    assert_eq!(v, Some(Value::Int(1)));
    w.teardown();
}
