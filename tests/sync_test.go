// Injected into Alloy's uploadsapi tests via go test -overlay.
// All files, cookies and database rows belong to the isolated Go fixture.
package uploadsapi

import (
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"testing"

	"github.com/zekurio/alloy/server/internal/api/clipsapi"
	"github.com/zekurio/alloy/server/internal/api/discoveryapi"
	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/games/gamestest"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestRuneSync(t *testing.T) {
	f := setup(t)
	user := testutil.CreateUser(t, f.Pool, testutil.UserOptions{})
	token := auth.RandomToken(32)
	f.Exec(`insert into auth_session (token_hash, user_id, expires_at, client_kind, scope, device_name)
        values ($1, $2, now() + interval '1 day', 'device', 'upload_draft', 'Alloy Sync')`,
		auth.HashToken(token), user.ID)
	f.Exec("insert into game (source, name, slug) values ('custom', 'Test Game', 'test-game')")
	sessions := testutil.Sessions(f.Pool)
	fake := gamestest.NewSteamGridDB(t)
	fake.Data("/search/autocomplete/CONTROL%20Resonant", `[{"id":5512140,"name":"CONTROL Resonant","types":["game"],"verified":true}]`)
	fake.Data("/games/id/5512140", `{"id":5512140,"name":"CONTROL Resonant"}`)
	catalogue := games.New(games.Options{Pool: f.Pool, Logger: logx.Discard(),
		SteamGridDB: games.NewClient(games.ClientOptions{APIKey: "test-key", BaseURL: fake.URL + "/api/v2"}),
	})
	t.Cleanup(catalogue.Close)
	discovery := httpx.NewRouter("/api/v1")
	discoveryapi.API{Config: f.cfg, Sessions: sessions, Games: catalogue}.Register(discovery)
	reads := httpx.NewRouter("/api/v1")
	clipsapi.API{Pool: f.Pool, Sessions: sessions, Clips: clips.NewStore(f.Pool), Log: logx.Discard()}.Register(reads)
	mux := http.NewServeMux()
	mux.Handle("GET /api/v1/clips/{clipId}", sessions.Attach(reads))
	mux.Handle("/api/v1/games/", sessions.Attach(discovery))
	// On servers with preview support, verify a real FFmpeg frame made it
	// through initiation before the first part can consume the ticket.
	mux.HandleFunc("PUT /api/v1/clips/{clipId}/upload/parts/{part}", func(w http.ResponseWriter, r *http.Request) {
		var missing bool
		err := f.Pool.QueryRow(r.Context(), `select to_jsonb(t) ? 'preview_jpeg' and to_jsonb(t)->>'preview_jpeg' is null
            from upload_ticket t where target_id = $1`, r.PathValue("clipId")).Scan(&missing)
		if err != nil || missing {
			t.Errorf("pending upload preview missing=%t, err=%v", missing, err)
		}
		f.Handler.ServeHTTP(w, r)
	})
	// Test-only owner action, separate from the scoped Sync API.
	mux.HandleFunc("POST /api/v1/fixture/remove/{clipId}", func(w http.ResponseWriter, r *http.Request) {
		removed, err := f.uploads.DeleteClipRowAndAssets(r.Context(), r.PathValue("clipId"))
		if err != nil || !removed {
			t.Errorf("fixture deletion removed=%t, err=%v", removed, err)
			w.WriteHeader(http.StatusInternalServerError)
			return
		}
		w.WriteHeader(http.StatusNoContent)
	})
	mux.Handle("/", f.Handler)
	server := httptest.NewServer(mux)
	defer server.Close()
	path := makeMP4(t, t.TempDir(), 2)
	cmd := exec.Command(os.Getenv("SYNC_TEST_BINARY"), "--ignored", "--exact", "api::tests::alloy_fixture")
	cmd.Env = append(os.Environ(), "SYNC_TEST_URL="+server.URL, "SYNC_TEST_TOKEN="+token, "SYNC_TEST_FILE="+path)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("Sync upload: %v\n%s", err, output)
	}
	if f.Count("select count(*) from clip where privacy='private' and upload_dedup_key like 'sha256:%' and published_at is null and status='processing'") != 1 {
		t.Fatal("expected one private, unpublished clip in processing")
	}
}
