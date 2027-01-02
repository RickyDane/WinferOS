# The agent benchmark on Debian 13 and Windows 11

**Prepared, not finished: there are no results for Debian 13 and Windows 11 yet.** They'll be added when the run is done. Until then the charts say "Coming soon..." for both;
the results for macOS and WinferOS 2.2 are in [BENCHMARKS.md](../../BENCHMARKS.md).

Paid: it uses a Claude plan, about $43 at list prices. [PLAN.md](PLAN.md) says what was decided before and what gets published. It runs on a Mac with Apple
silicon, Lima and a Windows 11 in Parallels that `ssh winfer-vm` reaches. Each step ends with nothing running and can be started again; it goes on
where it was. Nothing is installed on the Mac.

| Step | What it does | Cost |
| --- | --- | --- |
| `agents.sh check` | Only looks: room, VMs, what's still to do | – |
| `agents.sh windows-size` | Looks whether Windows has as many CPUs and GB as Debian gets. If not, shuts it down and changes that; `remove` sets it back | – |
| `agents.sh account` | Makes the account `wow-agent` in Windows (no administrator) and checks what it can reach | – |
| `agents.sh prepare` | Makes the Debian VM; the pinned tools and five projects on both | – |
| `agents.sh verify` | Every task with its known solution on both, no model; fixes the list of tasks | – |
| `agents.sh rehearse` | The whole way with a stand-in for the agent | – |
| `agents.sh sign-in` | The user pastes a token from `claude setup-token` | – |
| `agents.sh trial` | Four tasks per system with the real agent, kept apart | about $1 |
| `agents.sh run --detach` | All of it | about $43 |
| `agents.sh status` | How far it is | – |
| `agents.sh remove` | Account, VM, key and sign-in away, Windows' size back | – |

Options that every step needs in the same way: `--cpus 4 --memory 8` (the defaults). For all steps with Windows: `--nobody-here "<why>"` if the app Caffeine
fakes input, `--close steam`. For `run`: `--signal <host>:<port>`. `--on debian` or `--on windows` does `prepare`, `verify`, `rehearse` and `trial` for one.

**Size.** 4 CPUs and 8 GB, for both: more isn't possible in the Standard edition of Parallels. With a larger edition it can be more, as long as both get the same.

**Isolation.** The agents work without permission prompts. On Debian they have a VM of their own without any folder of the Mac. In Windows they have an account
without administrator rights that can't read the user's files; `account` stops if it can reach the Mac by Parallels' shared folders. Both have the network.

**Sign-in.** The token lies in `~/Library/Caches/wow-agents`, readable only for its owner, goes to a system as a file that's deleted as soon as it's read, and is
removed by `remove`. Nobody's sign-in is copied.

**Results.** `results/<system>/runs.jsonl`, one line per run, at once; `raw/` has the event streams. `void.jsonl` and `lost.jsonl` are what didn't count.

**After a restart of the Mac** the same `run` command goes on. A restart can't send the signal; `status` tells.

`test_agents.py` tests all of this without a VM or a model.
