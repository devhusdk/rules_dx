package initialisms

// HttpServer breaks the HTTP initialism.
type HttpServer struct{}

// Name returns the server name.
func (HttpServer) Name() string {
	return "server"
}
