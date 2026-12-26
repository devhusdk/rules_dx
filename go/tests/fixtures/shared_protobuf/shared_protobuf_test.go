package shared_protobuf_test

import (
	"testing"

	"example.com/roundtrip/api"
	"google.golang.org/protobuf/proto"
)

func TestGeneratedMessageRoundTrips(t *testing.T) {
	t.Parallel()
	data, err := proto.Marshal(&api.User{Name: "Ada"})
	if err != nil {
		t.Fatal(err)
	}
	var user api.User
	if err = proto.Unmarshal(data, &user); err != nil {
		t.Fatal(err)
	}
	if user.GetName() != "Ada" {
		t.Fatalf("GetName() = %q, want Ada", user.GetName())
	}
}
