// Injected into Funkbild's uploadsapi tests via go test -overlay.
// All files, cookies and database rows belong to the isolated Go fixture.
package uploadsapi

import (
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"testing"

	"github.com/elster-works/funkbild/server/internal/accounts"
	"github.com/elster-works/funkbild/server/internal/api/clipsapi"
	"github.com/elster-works/funkbild/server/internal/api/discoveryapi"
	"github.com/elster-works/funkbild/server/internal/api/meapi"
	"github.com/elster-works/funkbild/server/internal/api/mediaapi"
	"github.com/elster-works/funkbild/server/internal/auth"
	"github.com/elster-works/funkbild/server/internal/clips"
	"github.com/elster-works/funkbild/server/internal/games"
	"github.com/elster-works/funkbild/server/internal/games/gamestest"
	"github.com/elster-works/funkbild/server/internal/httpx"
	"github.com/elster-works/funkbild/server/internal/identity"
	"github.com/elster-works/funkbild/server/internal/logx"
	"github.com/elster-works/funkbild/server/internal/storage"
	"github.com/elster-works/funkbild/server/internal/testutil"
)

func TestRuneSync(t *testing.T) {
	f := setup(t)
	user := testutil.CreateUser(t, f.Pool, testutil.UserOptions{})
	path := makeMP4(t, t.TempDir(), 2)
	file, err := os.Stat(path)
	testutil.NoError(t, err)
	f.setQuota(user.ID, file.Size())
	token := auth.RandomToken(32)
	f.Exec(`insert into auth_session (token_hash, user_id, expires_at, client_kind, permissions, device_name)
        values ($1, $2, now() + interval '1 day', 'device', ARRAY['clips:upload_draft'], 'Funkbild Sync')`,
		auth.HashToken(token), user.ID)
	twoWay := auth.RandomToken(32)
	f.Exec(`insert into auth_session (token_hash, user_id, expires_at, client_kind, permissions, device_name)
        values ($1, $2, now() + interval '1 day', 'device', ARRAY['clips:read','clips:upload_draft'], 'Funkbild Sync')`,
		auth.HashToken(twoWay), user.ID)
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
	meapi.API{
		Clips:    clips.NewStore(f.Pool),
		Sessions: sessions, RateLimits: auth.NewRateLimits(sessions),
		Identity: identity.New(identity.Options{Pool: f.Pool, Settings: f.cfg, Sessions: sessions}),
		Accounts: accounts.New(accounts.Options{Pool: f.Pool}),
	}.Register(reads)
	mediaapi.API{
		Clips: clips.NewStore(f.Pool), Sessions: sessions, Storage: f.storage, Config: f.cfg,
	}.Register(reads)
	mux := http.NewServeMux()
	mux.Handle("GET /api/v1/me/storage", sessions.Attach(reads))
	mux.Handle("GET /api/v1/me/clips", sessions.Attach(reads))
	mux.Handle("GET /api/v1/clips/{clipId}", sessions.Attach(reads))
	mux.Handle("GET /api/v1/clips/{clipId}/media/original", sessions.Attach(reads))
	mux.Handle("/api/v1/games/", sessions.Attach(discovery))
	// Verify a real FFmpeg frame made it through initiation.
	mux.HandleFunc("PUT /api/v1/clips/{clipId}/upload/parts/{part}", func(w http.ResponseWriter, r *http.Request) {
		var missing bool
		err := f.Pool.QueryRow(r.Context(), `select preview_jpeg is null
            from upload_ticket where target_id = $1`, r.PathValue("clipId")).Scan(&missing)
		if err != nil || missing {
			t.Errorf("pending upload preview missing=%t, err=%v", missing, err)
		}
		f.Handler.ServeHTTP(w, r)
	})
	// Test-only admin and owner actions, separate from the scoped Sync API.
	// This fixture has no encoder. Commit the generated MP4 as the source
	// so the real owner listing and original-media handlers can serve it.
	mux.HandleFunc("POST /api/v1/fixture/ready/{clipId}", func(w http.ResponseWriter, r *http.Request) {
		id := r.PathValue("clipId")
		key := storage.ClipAssetDir(id) + "/source.mp4"
		// Copy the bytes. A hardlink would couple the recording's mtime to
		// publishing the source on the server.
		size, err := f.storage.Clips.PutFile(key, path)
		if err == nil {
			_, err = f.Pool.Exec(r.Context(), `update clip set status='ready', source_key=$2,
                source_content_type='video/mp4',source_size_bytes=$3,updated_at=now() where id=$1 and author_id=$4`,
				id, key, size, user.ID)
		}
		if err != nil {
			t.Errorf("commit original: %v", err)
			w.WriteHeader(http.StatusInternalServerError)
			return
		}
		w.WriteHeader(http.StatusNoContent)
	})
	mux.HandleFunc("POST /api/v1/fixture/quota/{mode}", func(w http.ResponseWriter, r *http.Request) {
		limit := file.Size()
		if r.PathValue("mode") == "lower" {
			limit = 1
		}
		f.setQuota(user.ID, limit)
		w.WriteHeader(http.StatusNoContent)
	})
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
	cmd := exec.Command(os.Getenv("SYNC_TEST_BINARY"), "--ignored", "--exact", "api::tests::server_fixture")
	cmd.Env = append(os.Environ(), "SYNC_TEST_URL="+server.URL, "SYNC_TEST_TOKEN="+token,
		"SYNC_TEST_FILE="+path, "SYNC_TEST_TWO_WAY="+twoWay, "SYNC_TEST_USER="+user.ID)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("Sync upload: %v\n%s", err, output)
	}
	if f.Count("select count(*) from clip where privacy='private' and defer_renditions and upload_dedup_key like 'sha256:%' and published_at is null and status='processing'") != 1 {
		t.Fatal("expected one private, unpublished clip with deferred renditions in processing")
	}
	if f.Count("select count(*) from clip where status='failed' and failure_reason='Storage quota exceeded'") != 1 {
		t.Fatal("expected the quota change to fail the first upload at finalize")
	}
}
