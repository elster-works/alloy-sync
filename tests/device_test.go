package authapi

import (
	"os"
	"os/exec"
	"testing"

	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestRuneSync(t *testing.T) {
	f := newFixture(t)
	user := f.user(testutil.UserOptions{})
	cookie := testutil.SessionCookie(t, f.Pool, user.ID)
	cmd := exec.Command(os.Getenv("SYNC_TEST_BINARY"), "--ignored", "--exact", "api::tests::device_fixture")
	cmd.Env = append(os.Environ(), "SYNC_TEST_URL="+f.BaseURL, "SYNC_TEST_COOKIE="+cookie.Value, "SYNC_TEST_USER="+user.ID)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("Device sign-in: %v\n%s", err, output)
	}
	if f.Count("select count(*) from auth_session where client_kind='device' and device_name='Alloy Sync'") != 0 {
		t.Fatal("expected the device session to be revoked")
	}
}
