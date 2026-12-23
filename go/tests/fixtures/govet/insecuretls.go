/* Package govet is a govet fixture. */
package govet

import (
	"crypto/tls"
	"net/http"
)

func Client() *http.Client {
	config := &tls.Config{InsecureSkipVerify: true}
	return &http.Client{Transport: &http.Transport{TLSClientConfig: config}}
}
