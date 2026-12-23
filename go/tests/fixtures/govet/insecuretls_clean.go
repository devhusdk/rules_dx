/* Package govet is a govet fixture. */
package govet

import (
	"crypto/tls"
	"crypto/x509"
	"net/http"
)

func Client(roots *x509.CertPool) *http.Client {
	config := &tls.Config{RootCAs: roots}
	return &http.Client{Transport: &http.Transport{TLSClientConfig: config}}
}
