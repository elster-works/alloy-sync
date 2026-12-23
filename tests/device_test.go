package authapi

import (
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"sync/atomic"
	"testing"

	"github.com/elster-works/funkbild/server/internal/api/adminapi"
	"github.com/elster-works/funkbild/server/internal/httpx"
	"github.com/elster-works/funkbild/server/internal/ml"
	"github.com/elster-works/funkbild/server/internal/testutil"
)

func TestRuneSync(t *testing.T) {
	f := newFixture(t)
	user := f.user(testutil.UserOptions{})
	cookie := testutil.SessionCookie(t, f.Pool, user.ID)
	// Use Funkbild's real discovery and sign-in config with the test server's
	// public origin, then let authapi handle the device flow.
	mux := http.NewServeMux()
	server := httptest.NewServer(mux)
	defer server.Close()
	public := httpx.NewRouter("/api/v1")
	adminapi.API{
		Sessions: f.sessions, PublicServerURL: server.URL, Version: "test",
		PublicAuthConfig: f.identity.PublicAuthConfig, Classifier: ml.NewClient(ml.Options{}),
		WithAdminAccess: f.identity.WithAdminAccess, Lockout: f.identity.LockoutCheck,
	}.Register(public)
	mux.Handle("GET /.well-known/funkbild", public)
	mux.Handle("GET /api/v1/instance/auth", public)
	var exchanged atomic.Bool
	mux.HandleFunc("POST /api/v1/auth/device/token", func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Cookie") != "" || r.Header.Get("Authorization") != "" || r.Header.Get("Origin") != "" {
			t.Error("device code exchange carried browser credentials or origin")
		}
		exchanged.Store(true)
		f.Handler.ServeHTTP(w, r)
	})
	mux.Handle("/", f.Handler)
	cmd := exec.Command(os.Getenv("SYNC_TEST_BINARY"), "--ignored", "--exact", "api::tests::device_fixture")
	cmd.Env = append(os.Environ(), "SYNC_TEST_URL="+server.URL, "SYNC_TEST_COOKIE="+cookie.Value, "SYNC_TEST_USER="+user.ID, "SYNC_TEST_USERNAME="+user.Username)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("Device sign-in: %v\n%s", err, output)
	}
	if !exchanged.Load() {
		t.Fatal("expected the Rust fixture to exchange a device code")
	}
	if f.Count("select count(*) from auth_session where client_kind='device' and device_name='Funkbild Sync'") != 0 {
		t.Fatal("expected the device session to be revoked")
	}
}
