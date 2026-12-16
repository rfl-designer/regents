---------------------------- MODULE PendingSignup ----------------------------
(***************************************************************************)
(* The sign-up through Tailscale Funnel (ticket #219), as the code does it. *)
(*                                                                         *)
(* Step 1: POST /invitations/{t} or /setup/{t} with the details puts a     *)
(*   PendingSignup in the session (actions/totp.rs PendingSignup::start,   *)
(*   from invitation_acceptances.rs start_signup and setup.rs store).      *)
(* Step 2: POST .../totp with the code (setup_totps.rs confirmed), then    *)
(*   one transaction (actions/invitations.rs accept_invitation or          *)
(*   actions/setup.rs redeem_setup_token): lock the link row, check it,    *)
(*   check the email, insert the User, its TOTP and the Member or Owner.   *)
(*                                                                         *)
(* Two browsers (Sessions) with two tabs each (Tabs), one email for all,   *)
(* one Invitation and one setup token (Links). A session can send the code *)
(* twice at once (Copies): a double submission. A request loads the        *)
(* session when it starts (Load) and acts on that copy, as a stored        *)
(* session does.                                                           *)
(*                                                                         *)
(* ReuseSecret, UniqueAsTaken and RevokeRechecks switch on the three       *)
(* fixes. "never" FALSE FALSE is the code before them; TLC finds a        *)
(* counterexample for each. "always" is the first version of fix 1, which  *)
(* the breaker agent found creating the account of the other tab.         *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS Sessions, Tabs, Copies, Data, MaxDetails,
    ReuseSecret,   \* fix 1, what a second submission for the same link does with the live secret:
                   \* "never" (new secret), "always" (keep it), "same" (keep it only for the same details)
    UniqueAsTaken, \* fix 2: the unique violation of users.email answers "email taken"
    RevokeRechecks \* fix 3: revoke_invitation checks again, under the lock, that the Invitation is pending

Links == {"invitation", "setup"}
None == [link |-> "none"]
Requests == Sessions \X Copies

VARIABLES
    pending,    \* session -> None or [link, secret, fresh, data]; data = the details typed
    screen,     \* session -> tab -> None or [link, secret, live, data]: what the tab shows
    link,       \* link -> "open" | "used"
    revoked,    \* links revoked or superseded (revoked_at, superseded_at)
    revoker,    \* "idle" | "checked" | "done": an owner revoking the Invitation
    users,      \* set of [secret, totp, data]: the Users with the one email
    members,    \* Members the Invitation created
    owners,     \* Owners the setup token created
    lockHolder, \* link -> {} or {request}: the row lock (lock_for_update)
    req,        \* request -> [pc, tab, data, snap, code, link, result]
    secrets     \* secrets made so far; the next one is secrets + 1

vars == <<pending, screen, link, revoked, revoker, users, members, owners, lockHolder, req, secrets>>

Idle == [pc |-> "idle", tab |-> "none", data |-> "none", snap |-> None, code |-> 0, link |-> "none", result |-> "none"]

Init ==
    /\ pending = [s \in Sessions |-> None]
    /\ screen = [s \in Sessions |-> [t \in Tabs |-> None]]
    /\ link = [l \in Links |-> "open"]
    /\ revoked = {}
    /\ revoker = "idle"
    /\ users = {}
    /\ members = 0
    /\ owners = 0
    /\ lockHolder = [l \in Links |-> {}]
    /\ req = [r \in Requests |-> Idle]
    /\ secrets = 0

(* Step 1. The handler checks the link and that the email is free, then   *)
(* writes a PendingSignup over whatever the session held. ReuseSecret says *)
(* when a live PendingSignup of the same link keeps its secret.            *)
SubmitDetails(s, t, l, d) ==
    /\ secrets < MaxDetails
    /\ link[l] = "open" /\ l \notin revoked
    /\ users = {}
    /\ LET live == pending[s] # None /\ pending[s].link = l /\ pending[s].fresh
           keep == live /\ (ReuseSecret = "always" \/ (ReuseSecret = "same" /\ pending[s].data = d))
           secret == IF keep THEN pending[s].secret ELSE secrets + 1
       IN /\ pending' = [pending EXCEPT ![s] = [link |-> l, secret |-> secret, fresh |-> TRUE, data |-> d]]
          /\ screen' = [screen EXCEPT ![s][t] = [link |-> l, secret |-> secret, live |-> TRUE, data |-> d]]
          /\ secrets' = IF keep THEN secrets ELSE secrets + 1
    /\ UNCHANGED <<link, revoked, revoker, users, members, owners, lockHolder, req>>

(* GET of the page again: show renders the enrollment of the session.     *)
Reload(s, t) ==
    /\ screen[s][t] # None
    /\ screen' = [screen EXCEPT ![s][t] =
          IF pending[s] # None /\ pending[s].fresh /\ pending[s].link = screen[s][t].link
          THEN [link |-> pending[s].link, secret |-> pending[s].secret, live |-> TRUE, data |-> pending[s].data]
          ELSE None]
    /\ screen' # screen
    /\ UNCHANGED <<pending, link, revoked, revoker, users, members, owners, lockHolder, req, secrets>>

(* handlers/invitations.rs destroy: the status is pending, read without  *)
(* a lock.                                                                 *)
RevokeCheck ==
    /\ revoker = "idle"
    /\ link["invitation"] = "open" /\ "invitation" \notin revoked
    /\ revoker' = "checked"
    /\ UNCHANGED <<pending, screen, link, revoked, users, members, owners, lockHolder, req, secrets>>

(* actions/invitations.rs revoke_invitation: lock the row, write          *)
(* revoked_at unless it is there. With RevokeRechecks it also needs the  *)
(* Invitation to be pending still.                                         *)
RevokeWrite ==
    /\ revoker = "checked"
    /\ lockHolder["invitation"] = {}
    /\ revoked' = IF RevokeRechecks /\ link["invitation"] # "open" THEN revoked
                  ELSE revoked \cup {"invitation"}
    /\ revoker' = "done"
    /\ UNCHANGED <<pending, screen, link, users, members, owners, lockHolder, req, secrets>>

(* console/setup_link.rs: a new setup link supersedes the open token. Its *)
(* UPDATE waits for the row lock and skips a token that is used by then.  *)
Supersede ==
    /\ lockHolder["setup"] = {}
    /\ link["setup"] = "open" /\ "setup" \notin revoked
    /\ revoked' = revoked \cup {"setup"}
    /\ UNCHANGED revoker
    /\ UNCHANGED <<pending, screen, link, users, members, owners, lockHolder, req, secrets>>

(* The tabs of a session once its PendingSignup is over.                  *)
Over(s) == [t \in Tabs |-> IF screen[s][t] = None THEN None ELSE [screen[s][t] EXCEPT !.live = FALSE]]

(* 900 s pass: the PendingSignup and every tab that shows it are over.    *)
Expire(s) ==
    /\ pending[s] # None /\ pending[s].fresh
    /\ pending' = [pending EXCEPT ![s].fresh = FALSE]
    /\ screen' = [screen EXCEPT ![s] = Over(s)]
    /\ UNCHANGED <<link, revoked, revoker, users, members, owners, lockHolder, req, secrets>>

(* The code request starts: the session is loaded, and the user types the *)
(* code of the secret the tab shows.                                      *)
Load(r, t) ==
    /\ req[r].pc = "idle"
    /\ screen[r[1]][t] # None
    /\ req' = [req EXCEPT ![r] = [pc |-> "loaded", tab |-> t, data |-> screen[r[1]][t].data, snap |-> pending[r[1]],
                                  code |-> screen[r[1]][t].secret,
                                  link |-> screen[r[1]][t].link, result |-> "none"]]
    /\ UNCHANGED <<pending, screen, link, revoked, revoker, users, members, owners, lockHolder, secrets>>

Finish(r, result) == [req EXCEPT ![r].pc = "done", ![r].result = result]

(* setup_totps.rs confirmed: no PendingSignup for this link, expired, wrong *)
(* code, or right code (forget the PendingSignup and go on). Every answer  *)
(* but a wrong code redirects the tab away from the code screen; forgetting *)
(* the PendingSignup ends it for the other tabs too.                       *)
Confirm(r) ==
    /\ req[r].pc = "loaded"
    /\ LET p == req[r].snap IN
       CASE p = None \/ p.link # req[r].link ->
                /\ req' = Finish(r, "back")
                /\ UNCHANGED pending
         [] ~p.fresh ->
                /\ req' = Finish(r, "expired")
                /\ pending' = [pending EXCEPT ![r[1]] = None]
         [] req[r].code # p.secret ->
                /\ req' = Finish(r, "wrong code")
                /\ UNCHANGED pending
         [] OTHER ->
                /\ req' = [req EXCEPT ![r].pc = "confirmed"]
                /\ pending' = [pending EXCEPT ![r[1]] = None]
    /\ screen' = CASE req'[r].result = "wrong code" -> screen
                    [] req'[r].result = "back" -> [screen EXCEPT ![r[1]][req[r].tab] = None]
                    [] OTHER -> [screen EXCEPT ![r[1]] = [Over(r[1]) EXCEPT ![req[r].tab] = None]]
    /\ UNCHANGED <<link, revoked, revoker, users, members, owners, lockHolder, secrets>>

(* The transaction locks the Invitation or setup token row and checks it. *)
LockLink(r) ==
    /\ req[r].pc = "confirmed"
    /\ lockHolder[req[r].link] = {}
    /\ lockHolder' = [lockHolder EXCEPT ![req[r].link] = {r}]
    /\ IF link[req[r].link] = "open" /\ req[r].link \notin revoked
       THEN req' = [req EXCEPT ![r].pc = "locked"]
       ELSE req' = [req EXCEPT ![r].pc = "release", ![r].result = "unavailable"]
    /\ UNCHANGED <<pending, screen, link, revoked, revoker, users, members, owners, secrets>>

(* User::query().filter(email).exists(): nothing locks an email that no   *)
(* row holds yet.                                                         *)
CheckEmail(r) ==
    /\ req[r].pc = "locked"
    /\ IF users = {}
       THEN req' = [req EXCEPT ![r].pc = "checked"]
       ELSE req' = [req EXCEPT ![r].pc = "release", ![r].result = "email taken"]
    /\ UNCHANGED <<pending, screen, link, revoked, revoker, users, members, owners, lockHolder, secrets>>

(* create!(User) + create_active + Member or Workspace; the link is used. *)
(* The unique index on users.email refuses a second row and the           *)
(* transaction rolls back: a database error, or with UniqueAsTaken        *)
(* "email taken".                                                         *)
Insert(r) ==
    /\ req[r].pc = "checked"
    /\ IF users = {}
       THEN /\ users' = {[secret |-> req[r].code, totp |-> TRUE, data |-> req[r].snap.data]}
            /\ link' = [link EXCEPT ![req[r].link] = "used"]
            /\ members' = IF req[r].link = "invitation" THEN members + 1 ELSE members
            /\ owners' = IF req[r].link = "setup" THEN owners + 1 ELSE owners
            /\ req' = [req EXCEPT ![r].pc = "release", ![r].result = "created"]
       ELSE /\ req' = [req EXCEPT ![r].pc = "release",
                                  ![r].result = IF UniqueAsTaken THEN "email taken" ELSE "server error"]
            /\ UNCHANGED <<users, link, members, owners>>
    /\ UNCHANGED <<pending, screen, revoked, revoker, lockHolder, secrets>>

(* Commit or rollback releases the row lock.                               *)
Release(r) ==
    /\ req[r].pc = "release"
    /\ lockHolder' = [lockHolder EXCEPT ![req[r].link] = {}]
    /\ req' = [req EXCEPT ![r].pc = "done"]
    /\ UNCHANGED <<pending, screen, link, revoked, revoker, users, members, owners, secrets>>

Next ==
    \/ \E s \in Sessions, t \in Tabs, l \in Links, d \in Data : SubmitDetails(s, t, l, d)
    \/ \E s \in Sessions, t \in Tabs : Reload(s, t)
    \/ RevokeCheck \/ RevokeWrite \/ Supersede
    \/ \E s \in Sessions : Expire(s)
    \/ \E r \in Requests, t \in Tabs : Load(r, t)
    \/ \E r \in Requests : Confirm(r) \/ LockLink(r) \/ CheckEmail(r) \/ Insert(r) \/ Release(r)

Spec == Init /\ [][Next]_vars

Symmetry == Permutations(Sessions) \cup Permutations(Tabs) \cup Permutations(Copies) \cup Permutations(Data)

-----------------------------------------------------------------------------
(* Invariants. *)

NoUserWithoutActiveTotp == \A u \in users : u.totp

(* An account is created only by the code of the secret its session holds, *)
(* and that secret becomes the TOTP of the User.                           *)
NoUserWithoutTheRightCode ==
    \A r \in Requests : req[r].result = "created" =>
        req[r].code = req[r].snap.secret /\ users = {[secret |-> req[r].snap.secret, totp |-> TRUE, data |-> req[r].snap.data]}

(* The account has the details of the tab whose code created it, not those *)
(* a second tab typed after it.                                            *)
AnAccountHasTheDetailsOfTheTabThatSentTheCode ==
    \A r \in Requests : req[r].result = "created" => req[r].snap.data = req[r].data

ARevokedInvitationNeverCreatesAMember == "invitation" \in revoked => members = 0

ASupersededSetupTokenNeverCreatesAnOwner == "setup" \in revoked => owners = 0

OneUserPerEmail == Cardinality(users) <= 1

(* The code sent twice, or by two browsers, creates one account.           *)
ADoubleCodeCreatesOneAccount == members + owners <= 1 /\ members + owners = Cardinality(users)

(* A code checked after the 900 s never creates anything.                  *)
AnExpiredSignupCreatesNothing ==
    \A r \in Requests : req[r].result = "created" => req[r].snap.fresh

(* Once the account exists, its session no longer holds the PendingSignup *)
(* with the password hash and the secret.                                  *)
ACreatedAccountLeavesNoPendingSignup ==
    \A r \in Requests : req[r].result = "created" =>
        pending[r[1]] = None \/ pending[r[1]].secret # req[r].snap.secret

(* Every refusal has a named answer for the form; none is a server error. *)
EveryRefusalHasAReason == \A r \in Requests : req[r].result # "server error"

(* The secret a tab shows inside its 900 s is the one its code checks     *)
(* against, while the session still holds the details of that tab: two    *)
(* tabs with the same details never leave a tab with a dead secret.       *)
EveryTabShowsTheLiveSecret ==
    \A s \in Sessions, t \in Tabs :
        (screen[s][t] # None /\ screen[s][t].live /\ pending[s] # None
            /\ pending[s].fresh /\ pending[s].link = screen[s][t].link
            /\ pending[s].data = screen[s][t].data)
            => screen[s][t].secret = pending[s].secret

=============================================================================
