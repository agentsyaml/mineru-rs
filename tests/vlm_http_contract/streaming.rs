use crate::support::{client, serve};
use axum::{Router, body::Body, response::Response, routing::post};
use bytes::Bytes;
use mineru::{VlmError, VlmRequest};

fn sse_response(chunks: Vec<&'static [u8]>) -> Response {
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from_stream(futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok::<_, std::convert::Infallible>(Bytes::from_static(chunk))),
        )))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocking_sse_requires_terminal_done_and_parses_wire_faithfully() {
    let good = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            sse_response(vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"\xc3",
            b"\xa9\"},\"finish_reason\":null}]}\r\n\r\n",
            b"data: {\"choices\":[{\"delta\":{}\r\ndata: ,\"finish_reason\":\"stop\"}]}\r\n\r\n",
            b"data: [DONE]\r\n\r\n",
        ])
        }),
    );
    let c = client(serve(good).await).await;
    let mut stream = c.stream_predict(VlmRequest::default()).unwrap();
    assert_eq!(stream.next().unwrap().unwrap(), "é");
    assert!(stream.next().is_none());

    for wire in [
        b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":null}]}\n\ndata: [DONE]\n\n"
            .as_slice(),
        b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: x\n\n"
            .as_slice(),
        b"data: {\"object\":\"error\",\"choices\":[{\"delta\":{\"content\":\"forged\"},\"finish_reason\":\"stop\"}]}\n\n"
            .as_slice(),
    ] {
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move || async move { sse_response(vec![wire]) }),
        );
        let mut s = client(serve(app).await)
            .await
            .stream_predict(VlmRequest::default())
            .unwrap();
        assert!(matches!(s.next().unwrap(), Err(VlmError::Protocol { .. })));
    }
}
