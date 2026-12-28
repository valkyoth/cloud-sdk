use super::*;
use alloc::format;

const BODY: &[u8] = b"scw\0data\n";

#[test]
fn s3_preserves_wire_bytes_and_sorts_encoded_pairs_without_collapsing_them() {
    let site = fixture(S3, "s3");
    let headers = [
        ok(RequestHeader::sensitive("X-Amz-Meta-Note", "Two   Words")),
        ok(RequestHeader::new(
            "Content-Type",
            "application/octet-stream",
        )),
    ];
    let path = "/a%20b/%2B%24/%C3%A5.txt?z=last&part=2&acl&part=%2F&part=1&part=1&part=";
    let prepared = site.prepare(Method::Put, path, BODY, &headers);
    let signed = ok(sign(prepared, &site.credentials(), NOW));
    let (head, body) = ok(signed.open(site.origin, NOW));
    assert_eq!(head.target().as_str(), path);
    assert_eq!(head.method(), Method::Put);
    assert_eq!(head.endpoint(), site.origin);
    assert_eq!(header(&head, "x-amz-meta-note"), "Two   Words");
    assert_eq!(header(&head, "x-amz-date"), "20130524T000000Z");
    assert_eq!(header(&head, "host"), S3);
    assert!(core::ptr::eq(body, BODY));
    assert_eq!(signed.prepared().operation_id(), prepared.operation_id());
    assert_eq!(
        header(&head, "authorization"),
        format!(
            "AWS4-HMAC-SHA256 Credential=TESTACCESS/20130524/fr-par/s3/aws4_request, SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date;x-amz-meta-note, Signature={}",
            vector("object")
        )
    );
    let canonical = "/a%20b/%2B%24/%C3%A5.txt?acl=&part=&part=%2F&part=1&part=1&part=2&z=last";
    let reversed = [
        ok(RequestHeader::new(
            "content-type",
            "application/octet-stream",
        )),
        ok(RequestHeader::new("x-amz-meta-note", "Two Words")),
    ];
    let other = site.prepare(Method::Put, canonical, BODY, &reversed);
    let other = ok(sign(other, &site.credentials(), NOW));
    assert_eq!(
        authorization(&other, site.origin),
        header(&head, "authorization")
    );
}

#[test]
fn s3_presign_preserves_existing_query_and_encodes_signed_header_names() {
    let site = fixture(S3, "s3");
    let headers = [ok(RequestHeader::new("Range", "bytes=0-9"))];
    let path = "/key?versionId=%2Fv%2B1&response-content-type=text%2Fplain";
    let prepared = site.prepare(Method::Get, path, b"", &headers);
    let signed = ok(presign(prepared, &site.credentials(), NOW, 60));
    let (head, _) = ok(signed.open(site.origin, NOW));
    let target = format!(
        "{path}&X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=TESTACCESS%2F20130524%2Ffr-par%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=60&X-Amz-SignedHeaders=host%3Brange&X-Amz-Signature={}",
        vector("share")
    );
    assert_eq!(head.target().as_str(), target);
    assert_eq!(head.headers().len(), 2);
    assert_eq!(header(&head, "range"), "bytes=0-9");
    ok(signed.with_presigned_url(NOW, |url| assert_eq!(url, format!("https://{S3}{target}"))));
}

#[test]
fn presigned_put_has_a_signed_checksum_for_exactly_one_body() {
    let site = fixture(S3, "s3");
    let prepared = site.prepare(Method::Put, "/key", BODY, &[]);
    let signed = ok(presign(prepared, &site.credentials(), NOW, 60));
    let (head, body) = ok(signed.open(site.origin, NOW));
    assert_eq!(body, BODY);
    assert!(head.target().as_str().ends_with(vector("upload")));
    assert!(
        head.target()
            .as_str()
            .contains("host%3Bx-amz-checksum-sha256")
    );
    let replacement = site.prepare(Method::Put, "/key", b"different", &[]);
    let different = ok(presign(replacement, &site.credentials(), NOW, 60));
    let (other, _) = ok(different.open(site.origin, NOW));
    assert_ne!(other.target(), head.target());
    assert_ne!(
        header(&head, "x-amz-checksum-sha256"),
        header(&other, "x-amz-checksum-sha256")
    );
}

#[test]
fn queue_and_topic_sign_the_query_protocol_body_without_s3_headers() {
    for (host, region, service, path, data, expected) in [
        (
            SQS,
            "fr-par",
            "sqs",
            "/tenant%20id/work",
            "Action=SendMessage&MessageBody=hello%20world&Version=2012-11-05",
            "queue",
        ),
        (
            SNS,
            "nl-ams",
            "sns",
            "/",
            "Action=Publish&Message=hello&Version=2010-03-31",
            "topic",
        ),
    ] {
        let site = fixture(host, service);
        let headers = [ok(RequestHeader::new(
            "Content-Type",
            "application/x-www-form-urlencoded",
        ))];
        let request = site.prepare(Method::Post, path, data.as_bytes(), &headers);
        let signed = ok(sign(request, &site.credentials(), NOW));
        let (head, body) = ok(signed.open(site.origin, NOW));
        assert_eq!(body, data.as_bytes());
        assert_eq!(head.headers().len(), 4);
        assert_eq!(
            header(&head, "authorization"),
            format!(
                "AWS4-HMAC-SHA256 Credential=TESTACCESS/20130524/{region}/{service}/aws4_request, SignedHeaders=content-type;host;x-amz-date, Signature={}",
                vector(expected)
            )
        );
    }
}
