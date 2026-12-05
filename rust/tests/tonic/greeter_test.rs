//! Tonic unary call over loopback.

#[cfg(test)]
mod tests {
    use greeter_proto::dx::tonic::v1::greeter_service_client::GreeterServiceClient;
    use greeter_proto::dx::tonic::v1::greeter_service_server::{
        GreeterService, GreeterServiceServer,
    };
    use greeter_proto::dx::tonic::v1::{SayHelloRequest, SayHelloResponse};
    use tokio::net::TcpListener;
    use tokio_stream::wrappers::TcpListenerStream;
    use tonic::{Request, Response, Status, transport::Server};

    struct Hello;

    #[tonic::async_trait]
    impl GreeterService for Hello {
        async fn say_hello(
            &self,
            request: Request<SayHelloRequest>,
        ) -> Result<Response<SayHelloResponse>, Status> {
            Ok(Response::new(SayHelloResponse {
                message: format!("hello {}", request.into_inner().name),
            }))
        }
    }

    #[tokio::test]
    async fn unary_call_over_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(tokio::spawn(
            Server::builder()
                .add_service(GreeterServiceServer::new(Hello))
                .serve_with_incoming(TcpListenerStream::new(listener)),
        ));

        let mut client = GreeterServiceClient::connect(format!("http://{addr}"))
            .await
            .unwrap();
        let reply = client
            .say_hello(SayHelloRequest { name: "dx".into() })
            .await
            .unwrap();
        drop(client);
        assert_eq!(reply.into_inner().message, "hello dx");
    }
}
