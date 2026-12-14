//! Which addresses fetch_page may reach.
use super::*;

#[test]
fn is_public_refuses_local_and_special_addresses() {
    for refused in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.101.132.29",
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "198.18.0.1",
        "::1",
        "::",
        "fe80::1",
        "fd00::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "64:ff9b::a00:1",
        "2002:c0a8:101::1",
        "2001:0:a00:1::80ff:fffe", // Teredo
        "2001:1::1",               // IETF protocol assignments, 2001::/23
        "2001:2::1",               // benchmarking
        "2001:20::1",              // ORCHIDv2
        "::ffff:0:7f00:1",         // SIIT
        "::ffff:0:a00:1",
        "64:ff9b:1::a00:1", // local-use NAT64
        "::1:0:0:1",
        "100::1",  // discard-only
        "3fff::1", // documentation
        "5f00::1", // SRv6 SIDs
        "4000::1", // outside global unicast 2000::/3
    ] {
        assert!(
            !is_public(refused.parse().unwrap()),
            "{refused} counted as public"
        );
    }
    for public in [
        "93.184.215.14",
        "1.1.1.1",
        "2606:4700:4700::1111",
        "2001:4860:4860::8888",
        "2a00:1450::1",
        "::ffff:8.8.8.8",
        "64:ff9b::808:808",
        "2002:808:808::1",
    ] {
        assert!(is_public(public.parse().unwrap()), "{public} refused");
    }
}

#[tokio::test]
async fn fetch_refuses_local_addresses_by_name_and_by_number() {
    let server = web_server(|_| Reply::new(200, "text/plain", "private")).await;
    let port = server.base_url.rsplit(':').next().unwrap().to_owned();
    let literal = fetch(&server.base_url, 0, is_public).await;
    assert_eq!(
        error_of(&literal),
        format!(
            "could not fetch {}/: 127.0.0.1 is a private or local address (127.0.0.1); fetch_page only reaches public addresses",
            server.base_url
        )
    );
    let named = fetch(&format!("http://localhost:{port}/"), 0, is_public).await;
    let error = error_of(&named);
    assert!(
        error.contains("localhost is a private or local address"),
        "{error}"
    );
    assert!(server.paths().is_empty());
}
