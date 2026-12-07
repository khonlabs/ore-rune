use super::*;

#[test]
fn a_form_escapes_all_but_the_unreserved_characters() {
    assert_eq!(encode(&[("a", "1"), ("b", "x y"), ("token", "1//0g+a/b=")]), "a=1&b=x%20y&token=1%2F%2F0g%2Ba%2Fb%3D");
    assert_eq!(encode(&[("scope", "openid email"), ("safe", "A-z0.9_~")]), "scope=openid%20email&safe=A-z0.9_~");
}

#[test]
fn a_query_reads_back_what_was_written_and_a_plus_is_a_space() {
    assert_eq!(
        decode("code=4%2F0Ab&state=x+y&empty=&bare"),
        [
            ("code".to_owned(), "4/0Ab".to_owned()),
            ("state".to_owned(), "x y".to_owned()),
            ("empty".to_owned(), String::new()),
            ("bare".to_owned(), String::new()),
        ]
    );
    let pairs = [("a", "ก ข/+="), ("b", "1")];
    let decoded = decode(&encode(&pairs));
    assert_eq!(decoded, [("a".to_owned(), "ก ข/+=".to_owned()), ("b".to_owned(), "1".to_owned())]);
}
