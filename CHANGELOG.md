# Changelog

All notable changes to Isoloom are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The spec file format has its own version (`version: 1` in `isoloom.yml`), which is
independent of the crate version. 1.0 is the first stable release and the first
stable spec format.

## [Unreleased]

### Changed

- **Debian 12 and 13, Alpine 3.24, Kali and Isoloom's own VMs boot Isoloom's own boxes.**
  Vagrant Cloud (HCP Vagrant), which served every built-in box, stops serving boxes on
  31 December 2026, after which a box not already on the computer can't be fetched. These OSes
  now boot `isoloom/<os>`, built from each distribution's signed installation media
  ([isoloom-boxes](https://github.com/isoloom/isoloom-boxes)) and read from Isoloom's registry,
  `https://boxes.isoloom.org` (`box_url`), with one build for VirtualBox, libvirt, VMware and
  Hyper-V. So do the router, the `shell` tool, the containers' host and the controller, now
  `isoloom/alpine-3.24` instead of `generic/alpine319`; libvirt and Hyper-V no longer swap in
  the roboxes `generic/debian12`. A provider that boots a box of its own (QEMU, UTM, Parallels,
  the other OSes' libvirt and Hyper-V boxes) still reads it from Vagrant Cloud. The other OSes
  and the Windows boxes are unchanged.

### Added

- `alpine@3.25` and `fedora@45`, booted on Vagrant from Isoloom's own boxes (`isoloom/alpine-3.25`, `isoloom/fedora-45`, on boxes.isoloom.org), Hyper-V included; their containers are pinned like the other releases. The families' defaults stay `alpine@3.19` and `fedora@42`. An imported box or image named for them (`fedora42`, `alpine-3.25`) is read as that release.
- **The controller installs a step's Ansible collections from GitHub when Ansible Galaxy is
  down.** Galaxy answered HTTP 503 for hours, and every VM environment's set-up failed at
  `ansible-galaxy install`. After its five tries, each collection in the step's requirements now
  comes from its own repository, `github.com/ansible-collections/<namespace>.<name>`: the tag of
  the version pinned, else of its latest release, built and installed as Galaxy would have it.
  Roles from a Git URL are installed as before; a role only Galaxy has still needs it.
- **A Debian VM whose box has no package lists gets them before its set-up.** Isoloom's own
  boxes are cleaned before they are packed, as a container image is, so a playbook installing a
  package without `update_cache` found nothing ("No package matching 'jq' is available"). Each
  Debian-family VM runs `apt-get update` once when it has no list; one that can't reach its
  mirrors says so and goes on.

### Fixed

- **On libvirt, two VMs fetching the same box no longer stop the VMs that start after them.** A
  missing box is fetched inside a VM's `vagrant up`; when two VMs fetch it at once, the second
  one's fetch fails ("already exists") and Vagrant goes on with the first one's box, but the start
  order took that inner failure for the VM's own, and the VMs waiting for it (the controller)
  weren't started. Only the VM's own `up` counts now.

## [5.1.3] — 2026-12-23

### Fixed

- **On Hyper-V, a VM gets 15 minutes to report its address, as it does to answer.** Vagrant's
  Hyper-V provider waits for the address first, on a limit of its own (`ip_address_timeout`, 120
  seconds by default) that the generated Vagrantfile left alone. A sysprepped Windows box sets
  itself up and restarts on its first boot, which can take longer: `vagrant up` failed with
  "Hyper-V failed to determine your machine's IP address within the configured timeout" while the
  machine was still getting ready.

## [5.1.2] — 2026-12-21

### Fixed

- **`cargo xtask test` no longer fails on Windows over rustdoc's own temporary folder.** rustdoc
  builds the doctests in a `rustdoctest*` folder and removes it when they end, ignoring a failure;
  on Windows the doctest it has just run can hold it open a moment longer, so the folder stayed and
  the leftover check failed on it. That folder is removed once cargo has exited, before the check.
  Only the test tooling changed: the `isoloom` binary and the generated files are as in 5.1.1.

## [5.1.1] — 2026-12-19

### Fixed

- **The Vagrant controller's package install no longer hangs on a slow mirror.** The default box
  (Alpine) downloads from mirrors.edge.kernel.org, which served Python at about 68 kB/s and stalled
  mid-download inside the VM, leaving `vagrant up` waiting with no end (GOAD-Light on libvirt, three
  times in a row). That box now uses Alpine's CDN (dl-cdn.alpinelinux.org), which sent the same
  9 MB in under a second; a mirror an image chose is left as it is. apk has no timeout of its own:
  each `apk add` now gets five minutes and three tries, ten seconds apart. On a Debian controller
  apt retries its downloads three times.

## [5.1.0] — 2026-12-18

### Changed

- **On libvirt, a Vagrant environment's VMs boot at once**, each after the VMs it starts after:
  its `depends_on`, its networks' gateways and its volumes' owners, Isoloom's router before every
  machine, and the controller after all of them. A VM whose `vagrant up` fails stops the ones
  waiting for it, naming it. GOAD-Light's three Windows Server VMs were ready in 2 min 41 s
  instead of about 12 minutes one after another. Every other provider still boots them one
  after the other, in that order (`VAGRANT_NO_PARALLEL`, now set unless the command's provider is
  libvirt).

## [5.0.2] — 2026-12-17

### Fixed

- **A VM whose libvirt box is made for SPICE starts on libvirt** (`peru/windows-server-2019-standard-x64-eval`,
  Isoloom's Windows Server 2019 box there): the box's `spicevmc` channel no longer comes with the
  VNC console Isoloom sets, which libvirt refused ("chardev 'spicevmc' not supported without spice
  graphics"), so the VM was never created. A VM's channels on libvirt are now the QEMU guest
  agent's only.

## [5.0.1] — 2026-12-17

### Fixed

- **A `healthcheck.http` page is checked in an image with neither `wget` nor `curl`** (a bare
  Debian with Python added, for one): through bash's `/dev/tcp`, passing on a 2xx or 3xx as `wget`
  does. In 5.0.0 such a machine never became healthy on Compose, so its start waited until it
  timed out.

## [5.0.0] — 2026-12-15

### Changed

- **Compose starts and checks readiness as Compose itself does: no `isoloom-probe` or
  `isoloom-jobs-done` service any more (breaking for an image with no shell).** A machine's
  healthcheck is written with what its image has (`CMD-SHELL`: a port through the image's `nc`,
  else bash's `/dev/tcp`; a `healthcheck.http` page through its `wget`, else `curl`), instead of a
  busybox a one-shot service copied into a volume every machine mounted. A machine whose image has
  no shell (distroless, `scratch`) and should be waited for needs a `healthcheck.test` as a list
  (a program and its arguments, run as Compose's `CMD`) and no port to probe. The set-up jobs no
  machine waits for are labelled `isothrum.job` and started after the rest, then waited for with
  Compose's `wait`: the start is `up -d --build --wait <the long-running services>`, `up -d
  --no-deps <the jobs>`, `wait <the jobs>` (the file's header and the Docker-on-a-VM start spell
  it out). Compose 2.20 or later (for `wait`). A machine pinned to an architecture the host can't
  run now fails with Docker's own `exec format error`. The Kubernetes and cloud container targets
  keep their probe.

### Dependencies

- jsonschema 0.64.1, saphyr-parser 0.4.1, and the minor and patch updates of the other crates
  and of CI's actions.

## [4.0.0] — 2026-12-13

### Added

- **`xcp-ng`: one VM per machine on an XCP-ng host, with no Xen Orchestra.** A new target beside
  `proxmox` and `esxi`: a Terraform module (`.isoloom/xcp-ng/main.tf`, provider
  `xenserver/xenserver`) that makes the VMs and their disks through the host's API (XAPI). What
  the provider has no resource for, the module does on the host over SSH with `xe`: a private
  network of the host per network, each OS's cloud image downloaded once and checked against its
  SHA-512 (Debian 12's by default, pinned), each VM's disk written from it with a NoCloud
  cloud-init seed on a second disk, and each VM started. A router VM joins the networks to the
  host's own (`uplink_network`), forwards with the `reach` rules and the published ports, and
  seals the `internet: false` networks once the machines are set up; Terraform sets each machine
  up over SSH through it. Linux on x86-64 only: Windows machines, data disks and arm64 are
  refused. [XCP-ng](docs/guide/targets/xcp-ng.md).

- **`vagrant-docker`: the containers on one VM Vagrant builds.** A new target beside
  `cloud-docker`: the `docker` target's Compose file, run by Docker on one Debian 12 VM,
  `docker-host`, in `.isoloom/vagrant-docker/Vagrantfile`. It runs on every Vagrant provider,
  a standalone ESXi host among them (vagrant-vmware-esxi), so a container lab runs on a computer
  with Vagrant and no Docker, or on an ESXi server, as one VM rather than one per machine:
  - the VM is sized for every container at once, as the cloud Docker host is, and is on none of
    the spec's networks (they are Docker's, inside it); on ESXi, on the management port group;
  - the project goes in with the Compose file's folder; Docker is installed from Docker's
    repository, then the Compose file starts with the inputs and secrets the containers read,
    from the host's environment, in base64;
  - each published port is forwarded from this computer's loopback at the runner's host port,
    and answers on the VM's own address.

  `Target` gains a variant: a breaking change for code that matches on it.

- **`cloud-vm`: more OSes on the clouds, Windows on Google Cloud, a TPM for Windows on AWS.**
  Each image was checked against the cloud's own catalogue:
  - AWS: Debian 11, Ubuntu 16.04, 18.04 and 20.04 (16.04's and 18.04's AMIs are deprecated, and
    the lookup asks for them), Rocky Linux 9, AlmaLinux 9 and CentOS 7 (deprecated), each from
    its project's own account.
  - Azure: Ubuntu 18.04 and 20.04, AlmaLinux 9 and CentOS 7.9. Rocky Linux's image carries a
    Marketplace plan whose terms an account must accept, and Debian 11's is gone from Azure, so
    both are still refused there, as Ubuntu 16.04 and Windows Server 2016 are (no image of theirs
    boots from NVMe: see below).
  - Google Cloud: Rocky Linux 9, AlmaLinux 9, and Ubuntu 18.04 and 20.04 as Ubuntu Pro (the only
    images Google still supports for them, billed a little more per hour), and Windows Server
    2016 to 2025: an `isoloom` administrator and WinRM (NTLM) from the startup script, then the
    same WinRM set-up as on AWS and Azure. The controller's Ansible now signs in to Windows with
    NTLM there too.
  - Linode: Debian 11 and Ubuntu 20.04 (deprecated by Linode, still offered), Rocky Linux 9,
    AlmaLinux 9 and Kali.
  - A Windows machine with a TPM on AWS runs on Amazon's NitroTPM image of its OS
    (`TPM-Windows_Server-*`), which the plan checks has NitroTPM before starting it.

  Refusals now write AlmaLinux and CentOS as their projects do.

- **`cloud-container`: the containers on a cloud's managed container service, with no VM.** A new
  target beside `cloud-docker`, one Terraform module per cloud under
  `.isoloom/cloud-container/<cloud>/`, written feature by feature from what each cloud's service
  can run: what it can't is refused with the reason, and [the matrix](docs/matrix.md) has a
  column per cloud. AWS is the first, on ECS Fargate:
  - one service of one task per machine, in a VPC whose subnets are the spec's networks; machines
    find each other by name through a private namespace (Fargate picks the addresses);
  - `reach` as security groups, published ports on one Network Load Balancer open to
    `allowed_cidr`, `internet: false` networks sealed by a network ACL once every service is
    steady;
  - files, secrets and own volumes in the task, `setup` scripts run in the machine's task with the
    project's files (from a bucket of the environment);
  - checks through ECS Exec, their commands in the `checks` output, with a private endpoint when
    they stand on a sealed network.

  Every machine names a published image (`app.image`): nothing is built in the cloud, so a
  machine with only `app.build` is refused there. The module passes `terraform validate`, `tflint`
  and its `terraform test` suite, and the `air-gapped` example was applied on AWS: both
  machines reached each other by name, and neither reached the internet once sealed. The
  cluster keeps no log of ECS Exec sessions, which would hang on a sealed network otherwise.

  Azure and Google Cloud follow, each refusing with the reason what its service can't give:
  - **Azure, on Container Apps**: one app of one replica per machine in an environment of the
    Consumption profile, on one network (a subnet of its exact range, a /27 at least). The apps
    reach each other by name through the environment's ingress, on the one port each declares
    (HTTP on 80, TCP on its own number); published ports answer on the environment's address
    from `allowed_cidr`; `internet: false` is sealed by a network security group once every app
    is made; files, secrets and own volumes are placed by an init container; checks run through
    `az containerapp exec`, each runner written as a program of its own (it takes no
    arguments). Several networks, UDP, several ports on a machine, `setup` scripts and script
    checks are refused.
  - **Google Cloud, on Cloud Run**, narrow: a service takes HTTP at its own URL and has no exec,
    so the module runs one machine serving plain HTTP on one port, with no checks of the spec's
    own. Published, it answers over HTTPS to callers allowed to invoke it; `internet: false`
    sends its traffic into a subnet with no way out. It has no column in the matrix, whose
    probe machine (a Redis server with no port) it refuses; its rules are in its docs. The
    matrix's probe machines are now `box` and `peer`: an Azure app's name is two characters at
    least.

  Both modules pass `terraform validate`. The check runners reach the machines by their bare
  names on every cloud (`web`, not `web.<environment>.internal`), which Container Apps resolves
  and AWS's VPC searches.

- **Kali runs on Proxmox.** Kali publishes its cloud image only as a `.tar.xz` holding a raw disk,
  which Proxmox's download API can't unpack, so a Kali machine was refused there ("no Proxmox
  image for `kali`"). The Proxmox module now downloads Kali's pinned release as `vztmpl` content,
  checks its SHA-256, unpacks and converts it to qcow2 on the node over the SSH it already signs
  in with for its snippets, and boots the VM from it. The converted image is deleted from the node
  when the environment is destroyed. `image_datastore` must hold `vztmpl` content (`local` does).

### Changed

- **Breaking: `isoloom_spec::model::Target` gains `CloudContainer`, `VagrantDocker` and
  `XcpNg`,** and `Target::ALL` is a `[Target; 12]`. A `match` on `Target` needs an arm for each
  new target. Specs don't change: every spec 3.0.0 took validates and means the same.

- **A drawing's unwired machines get a network.** `isoloom-topology` puts a machine drawn on no
  LAN and with no cable (a switch's own machine aside) on a LAN of its own, `lan` (`lan-2`... when
  the drawing has one of that name), the first `10.10.<n>.0/24` no other network's block
  overlaps, reaching the internet. A project of one container compiles to a spec Isoloom accepts
  instead of failing with "declare at least one network".

- **The editor's downloads are a project to unzip and run.** `isoloom-wasm`'s `bundle` and
  `bundle_target` zips hold `README.md` (what each folder is, with its target's start and stop
  commands), `isoloom.yml`, the project's own files, and each target's files in a visible folder
  (`docker/`, `kubernetes/`, `vagrant/`, `cloud-docker/aws/`...) instead of the hidden
  `.isoloom/`, without `resolved.json` and `.isoloom/.gitignore`. The files name each other where
  they are: every `.isoloom/` goes, a climb to the project loses the step the folder lost, and a
  copy of the project into a machine leaves each folder out as it left `.isoloom/` out. One
  target's zip holds the folders its files use (Kubernetes the Dockerfiles it builds, a cloud's
  Docker VM the Compose project it runs). The plan's files keep Isoloom's paths, and the CLI
  writes `.isoloom/` as before.

### Fixed

- **An Azure container lab's destroy ends.** azurerm 5.8 read the empty answer that ends a
  Container App's or its environment's delete as JSON and failed, though the delete succeeded
  (hashicorp/terraform-provider-azurerm#33433). The modules now pin azurerm `~> 5.16.0`; checked
  live, the app's destroy completes.

- **Azure VMs deploy on a new subscription, with no quota request.** A new subscription (a
  student's, a pay-as-you-go one) gets no Bsv2 quota, and B-series v1 is capacity-restricted
  there, so no Azure machine could be made. Isoloom now picks the Dalsv6 and Dasv6 sizes
  (`Standard_D2als_v6` and up), which such a subscription deploys by default. They boot from NVMe
  only: every VM and the `cloud-docker` host set `disk_controller_type = "NVMe"`, Ubuntu 24.04
  moves to Canonical's image that supports it, and Ubuntu 16.04 and Windows Server 2016, whose
  images don't, are refused on Azure.
- **A Google Cloud machine goes in a zone the project may use.** The module put every machine in
  its region's `-a` zone, which a project isn't always allowed (`europe-west1-a` refused one); it
  now takes the region's first zone that is up.
- **A machine that fails to be made fails the apply at once.** The controller's readiness wait was
  already running when a machine failed (Google Cloud's free trial refusing a Windows VM), and it
  waited for that machine until its own wait gave up, half an hour on. It now comes after every
  machine's instance, so Terraform never starts it when one fails.

- **A Proxmox VM keeps its first set-up when the environment grows.** Each VM's cloud-init snippet
  names every machine in its hosts file, so adding a machine to a running environment changed every
  snippet, and Proxmox replaced each VM and ran its set-up again. A set-up that can run only once
  (a one-time token, say) then failed. A Proxmox VM now ignores later changes to its snippet
  (`ignore_changes` on `initialization[0].user_data_file_id`), as the clouds' machines already do.
- **A Windows machine on Google Cloud has its providers' versions.** Its module uses `random` (the
  password) and `time` (the wait for its restart) but didn't list them in `required_providers`, so
  Terraform took any version.
- **A container module declares only what it uses.** On AWS and Azure, `allowed_cidr` is declared
  when a container publishes a port, and `local.root` when a container reads a project file; an
  environment with neither had both unused. The runner gives `allowed_cidr` as `TF_VAR_`, which
  Terraform ignores where it isn't declared.

- **A Hyper-V step's failure is one sentence.** The Vagrantfile's Hyper-V PowerShell failed with
  PowerShell's whole error record (where it stopped, its category, its id) after the reason: it
  says the reason alone. A declined UAC prompt for the port relay always says "Hyper-V: the
  administrator prompt to relay the published ports was declined", so whatever runs Vagrant can
  tell it from another failure.

- **A Hyper-V lab's published ports relay for a member of Hyper-V Administrators.** Such an
  account manages Hyper-V unelevated, but Windows' port proxy takes only an elevated
  administrator, so `vagrant up` failed with "netsh interface portproxy add failed" (netsh's own
  reason thrown away). Unelevated, the Vagrantfile now sets and removes the relays through one
  UAC prompt, only when they aren't already as wanted (a restart at the same address asks
  nothing, nor a deletion whose relays are gone), and a failure says netsh's reason.

### Security

- **serde_json 1.0.157.** 1.0.154 had three advisories (RUSTSEC-2026-0649, -0650 and -0659):
  a `RawValue` read from a map holding more than one JSON value, a nesting limit a `RawValue`
  went around, and undefined behaviour reading a map with `bool` keys. The zip advisories'
  ignores are gone with zip 9.

## [3.0.0] — 2026-11-23

### Added

- **A download per CPU architecture, and the catalogue's MySQL 8.4.7 native on arm64.** A `file`
  step's `url` and `sha256` may each be one per architecture (`url: { amd64: <url>, arm64: <url>
  }`, `sha256` likewise): the machine downloads its own architecture's file where the step runs
  (the shell library by `uname -m`, Ansible by the host's `architecture` fact, PowerShell by
  `PROCESSOR_ARCHITECTURE`), and a machine of an architecture none is for fails the step. The
  `mysql` entry uses it: `mysql@8.4.7` installs Oracle's arm64 build on an arm64 VM (or a
  container built from the OS) and its x86-64 build elsewhere, on Ubuntu 22.04 and now Debian
  12, where a container runs MySQL's official 8.4.7 image (published for both architectures).
  So a lab no longer pins `hardware: { arch: amd64 }` for MySQL, which an Apple silicon computer
  emulated. The older releases stay x86-64 only.

- **The catalogue's `mysql` takes a port, first-start scripts and the application user's
  privileges.** `with: { port: 3207, init: db/, privileges: SELECT }`: the server and its
  clients use the port (the machine's `mysql` port follows it); the folder's `*.sql`, `*.sql.gz`
  and `*.sh` run once at the first start on the application database, as the image's
  /docker-entrypoint-initdb.d; the user gets only the privileges given on that database instead
  of all of them. The same in every form: the official image, the container built from the OS,
  and a VM.

- **An input may declare a `default`, so a lab starts without a launch.** `inputs: { TOKEN:
  { default: dev-launch-token } }`: given no value (unset or empty), the input is its default
  on every target, else empty as before. Compose writes `${TOKEN:-dev-launch-token}` (an input's
  file with a default is a config, not a secret, which Compose refused to create while its
  variable was unset); Terraform gives the variable that default; a Vagrant VM keeps the default
  the first time and a given value over it; Ansible's lookups and Helm's `values.yaml` fall back
  to it. A default is text without a NUL or a `}` (`""` starts it empty); it is written in the generated
  files, so a sensitive input's default that reads like a real secret gets a warning
  ([spec](docs/spec.md#inputs), [security](docs/explanation/security.md)).

- **A Proxmox server whose lab bridge only its node reaches.** The `proxmox` module takes a
  SOCKS5 proxy, `ssh_proxy_host` and `ssh_proxy_port` (unset by default): Terraform's SSH
  connections to the router and the machines (the waits for their set-up, the seal) go to it
  first. A tunnel to the node (`ssh -N -D`) then reaches a router whose uplink is on a NAT bridge;
  without one, the apply waited for the router until it timed out.

- **A Vagrant environment's ports stay where they were across a park and a resume.** Each
  forwarded port that isn't fixed reads `HOST_PORT_<MACHINE>_<GUEST>_<PROTO>` first (the
  machine's name upper-cased, every other character `_`; the guest port; `TCP` or `UDP`), the
  host port the runner kept from an earlier operation, then the run's choice
  (`ISOLOOM_HOSTPORTS`), then its published number, with `auto_correct` kept. Hyper-V's relay
  takes the same number. qemu, UTM and VMware forward afresh at each start, so a resumed
  environment's URLs no longer move ([Vagrant](docs/guide/targets/vagrant.md#host-ports)).

- **UTM runs an environment's VMs again, each on its networks (the `vagrant` target's `utm`
  provider).** vagrant_utm (0.2.0) makes no adapter for a private network and sets no address,
  so the Vagrantfile does both: each network is an isolated vmnet network (QEMU's `vmnet-host`
  with an id made from the copy's folder and the network's name: its VMs only, not the Mac nor
  another network, no DHCP), a VM's adapters there are set before each boot (a typed action
  trigger on the plugin's `Boot`, virtio cards with fixed MACs, Isoloom's earlier QEMU arguments
  replaced and the plugin's own kept), and its addresses are set once it answers, by MAC, with
  Hyper-V's scripts. A VM boots a UTM box: `utm/bookworm` for Debian 12 and Isoloom's own VMs,
  `utm/ubuntu-24.04`; another OS takes `overrides.vagrant.machines.<m>.boxes.utm` (the spec
  schema's `boxes.utm`), else UTM refuses the spec saying so. UTM refuses data disks, bridged
  networks, a TPM and a machine's own boot, stops `vagrant up` on nested virtualization, and
  offers no console (SPICE). `vagrant/utm` is a matrix
  column again. Breaking for the Rust API: `ProviderBoxes` and
  `VmImage` have a new public field, `utm`.

- **A machine built from a Dockerfile has a true VM form (#295).** On a target that runs VMs, a
  machine written as `app.build` with no `app.steps` of its own takes the VM form its Dockerfile
  translates to: the base image's OS, its `RUN`, `COPY`, `ENV`, `USER` and `WORKDIR` as steps, and
  its command as the machine's service. A service image the Dockerfile starts `FROM` (MySQL,
  MariaDB, PostgreSQL, PHP, Python, Node, Go, Gitea, MongoDB...) installs its catalogue entry's VM
  recipe, pinned to the image's exact release, and keeps the image's first-start contract; a line
  with no VM form is refused at that line. `isoloom bases fetch` vendors the base images the
  catalogue doesn't have.
- **A port declares the fixed login its service ships with (#296).** `login: { user, password }`
  on a port written in full is kept on the spec's port (`isoloom_spec::model::Login`,
  `model::Port::login`), so an embedder reading the spec through the library shows the sign-in
  next to the port it belongs to. For a training environment's published account only, never a
  secret (a secret is an input); a login names its account. Nothing of it reaches the rendered
  files. Breaking for the Rust API (a new public field on the spec's `Port`s).
- `isoloom_spec::shell::here_tag` and `isoloom_spec::shell::heredoc`: a here-document's
  terminator chosen so no line of its text ends it, and the whole document written with it.
- **`isoloom_plan::Names` (`Environment::names`): every name an environment takes on the host,
  built in one place.** A VM's display name (VirtualBox, VMware Desktop, Parallels, UTM), its
  Hyper-V and ESXi name, its libvirt domain and the environment's libvirt prefix, and each
  network's host name (VirtualBox internal network, libvirt network, Hyper-V private switch, the
  hybrid Docker host's network) all come from the environment's name, which carries its
  instance's suffix. The Vagrantfiles and the run manifests of the `vagrant`, `docker-vm` and
  `hybrid` targets now read them there, so the two can't drift apart, and a test holds two
  instances of the VM examples to disjoint VM, network and prefix names (#285). Two copies of
  one environment are also told apart by their key (below).
- **`isoloom-topology` and `isoloom-wasm`, the topology editor's compiler and its WebAssembly
  engine, moved here from Isothrum** (where they were `isothrum-compiler` and `isothrum-wasm`):
  a network drawn in an editor becomes an `isoloom.yml` and its project files, and in the
  browser every target's files and the zips to download. `cargo xtask wasm` builds the engine
  (`isoloom_wasm.js`, `isoloom_wasm_bg.wasm`); the JavaScript exports keep their names.

### Changed

- **`isoloom_spec::syntax::Unresolved` is an enum (breaking):** a placeholder that can't be read
  is `Unresolved::Unclosed`, one that names nothing the spec has is `Unresolved::Unknown`, each
  holding its reason; `reason()` and `code()` replace the `reason` and `unclosed` fields.
- **`isoloom_spec::probe::Url::scheme` is a `Scheme` (breaking):** `Scheme::Http` or
  `Scheme::Https`, with `as_str()`, in place of the `https: bool` field.
- **Targets are presented by what they write and the validators that check it**, not by tiers of
  real runs: `isoloom targets` ends with each generated target's validators, and `isoloom matrix`
  and `docs/matrix.md` have a validators table (target, what it writes, validated by) in place of
  the tiers; the matrix's column headers carry no tier. The validators are the ones `cargo xtask
  verify` runs, with `terraform test` from `cargo xtask tf-test`.
- **Two copies of one environment never share a VM, network or libvirt domain name, numbered or
  not (#285).** **Breaking:** every name a Vagrantfile gives on the host carries the copy's key
  after the environment's name: `<env>-<key> - <machine>` (VirtualBox, VMware Desktop,
  Parallels, UTM), `<env>-<key>-<machine>` (Hyper-V, ESXi), the libvirt prefix `<env>-<key>_`,
  and `isoloom-<env>-<key>-<network>` (VirtualBox internal network, libvirt network, Hyper-V
  private switch, the hybrid Docker host's interfaces). The Vagrantfile reads the key when Vagrant
  loads it, from `ISOLOOM_KEY` (six lowercase letters or digits; another value stops the load),
  which a runner sets for every command of a run; unset (`vagrant up` by hand), it makes one from
  its folder's path, so two copies in two folders differ too. `isoloom_plan::Names` gives each name
  as a `HostName` (with a key, around the key, or without it); `KEY_VAR` and `KEY_LEN` are new.
  The run manifest names no VM (`vm_names` is empty) and no Vagrant network (`native` absent): a
  runner finds the VMs by the ids Vagrant records. A Hyper-V adapter's MAC address and the
  hybrid host's Docker networks, which are the copy's own already, keep their names without the
  key. A copy started before keeps working through Vagrant, which finds its VMs by the ids it
  recorded, but stop it before the upgrade to keep its VMs' names and networks consistent.
- **`isoloom_render::steps::project_unpack` and `windows_project_unpack` take a `TopFolder`
  (`Kept`, `Stripped`) instead of a `strip: bool`** (breaking, for 3.0): a call says what it does
  with the archive's top folder instead of passing a bare `true` or `false`.
- **A lab that doesn't plan for a target is a failure, never a target shown as generated
  (#381).** **Breaking, for library users:** `isoloom_targets::refusal`, `refusal_on` and
  `cloud_refusals` return a `Result` (`GenerateError::Internal` when the lab doesn't plan, as
  `generate` fails there), not an `Option` that read such a lab as generated; `isoloom targets`
  and the capability matrix fail with it, and the resolved snapshot's `targets` lists it under
  `failed`, a key it has only then.
- **Errors split by what can return them (#381).** **Breaking, for library users:**
  `isoloom_spec::instance::apply` fails with its own `InstanceError` (`Number`, `Name`, `Port`,
  `Docker`, `Ipv6`), no longer five variants of the crate-wide `isoloom_spec::Error`. A lab
  whose built-in catalogue doesn't load fails to plan with the new `PlanError::Catalogue`, never
  plans with an empty catalogue.

### Removed

- **The `cloud-services` target and the spec's `cloud:` section** (`provider`, `terraform`,
  `vars`, `outputs`, `hourly_usd`, `before`, `env`, `apply_retries`, `requires`), for now: a spec
  with `cloud:` is refused with "cloud-services is not supported in Isoloom 3.0". The
  `{{ cloud.outputs.<name> }}` placeholders and the `cloud-bucket` example go with it. Breaking for
  the Rust API: `Target::CloudServices` and `Shape::Cloud` are gone (`Target::ALL` has 9 targets);
  `isoloom_spec::CloudServices`, `model::CloudProvider` and `model::CloudServices` are gone, with
  `model::Spec::cloud` and `syntax::Spec::cloud`; `placeholder::Reference::CloudOutput` is gone;
  `isoloom_plan::NotPossible::{CloudServicesOnly, NoCloud}` are gone; so is
  `isoloom_terraform::CloudServicesBackend`. The resolved snapshot has no `cloud` section.
- **The tier list.** `tiers.json`, `cargo xtask tiers record` and `isoloom_targets::tiers` (`Tier`,
  `TierEntry`, `Run`, `RunResult`, `HostOs`, `Date`) are gone, with every run-evidence claim.
  Breaking for the Rust API: `tiers::variants` is `isoloom_targets::validators::variants`, and
  `isoloom_targets::validators` (`Validated`, `of`, `all`) says what each target writes and its
  validators; `Matrix::tiers` is `Matrix::validators`. Breaking for `--json`: `isoloom targets
  --json` gives each target's `writes` and `validators` in place of `tiers`, and `isoloom matrix
  --json` a `validators` list in place of `tiers`, its columns without tiers.
- **The `docker-vm` and `hybrid` targets.** Every machine now runs in its true form: a container on
  the container targets, a VM on the VM targets (a container machine taking the VM form its
  Dockerfile or its OS gives it). A lab that used `docker-vm` runs on `docker` (its containers) or
  on `vagrant` (their VM forms); one that used `hybrid` runs on `vagrant`, its containers in their
  VM forms.
- **The run manifest (`run.json`) and the `isoloom-manifest` crate.** Each target writes its tool's
  native files only, complete enough that `docker compose up -d --wait`, `vagrant up` and
  `terraform apply` bring the environment to ready. The schema
  (`schemas/run-manifest-v1.schema.json`) and its fixtures go with the crate. The contract's
  names, the project copy's rules, the project-relative path and the ready and check lines'
  grammars live in `isoloom-spec` (`isoloom_spec::contract`, `ignore`, `path::RelPath`,
  `ready_line`, `check_line`). Breaking for the Rust API: `Backend::run_manifest`,
  `Backend::run_manifests` and `Placed` are gone, with `isoloom_render::run_manifest`;
  `isoloom_compose::guest` is replaced by `isoloom_compose::vm_start` (`VmStart { start, values }`);
  `isoloom_terraform::cloud_docker_manifests` is gone. The capability matrix loses its graphical
  consoles section, which the run manifests fed.

### Fixed

- **An instance keeps a fixed port's number, on every target.** `isoloom_spec::instance::apply`
  moved every published port by 100 per instance, `publish: { host: 8080, fixed: true }`
  included: instance 1 published it on 8180 (Compose, Vagrant's forward, a Terraform module's
  firewall and `published` output, the snapshot's URL and the message), where the app's own
  pages, which call 8080, don't reach it. A fixed port now keeps its number in every instance:
  that port or nothing, as the spec says, so two copies of the environment collide when they run
  (the second can't start while the first holds it), never when they are made. An instance
  whose moved port lands on a fixed one is still refused.

- **On Compose, an input's file with a default keeps its value when a start gives none.** The
  inputs job wrote each file at every `up`, an unset variable falling back to the spec's
  default: a start given no value again (a resume once the values given at the first start are
  gone, as after the runner restarted) put the default in place of the value the environment
  was started with. The config now marks a value given (`${NAME:+g}-${NAME:-default}`), and the
  job writes the file when one is, or when its volume holds none yet (the first start: the
  default); otherwise it keeps the file. An empty value counts as none given, as before.

- **On Compose, an input's file with a default holds exactly its value, an empty one
  included.** It was a config whose `content` is `${NAME:-default}`: with an empty value (a
  default of `""`, or an empty variable) Compose mounted the Compose file's own folder at the
  file's path instead of an empty file, and a machine reading it failed (`Is a directory`). Each
  machine with such files now has a one-shot job, `isoloom-inputs-<machine>`, that writes them
  into a volume of its own (the value from a config that is never empty, its first byte
  dropped), and the machine and its `setup` jobs mount each file read-only from there once the
  job is done: an empty value is an empty file and a value its exact bytes, as on a VM. The value
  stays out of the generated files, the images and every container's environment.

- **A Vagrant VM resolves names on a network whose resolvers don't serve DNSSEC keys.** The
  roboxes `generic/*` boxes (libvirt's and Hyper-V's Ubuntu) ship systemd-resolved validating
  DNSSEC (`DNSSEC=yes`) against public servers of their choice; where one of them answers without
  the keys, every name failed (`DNSSEC validation failed: missing-key`), and with it the VM's
  packages and downloads. Each Linux VM gets a `resolver` provisioner that, when its resolved.conf
  enforces DNSSEC, sets it back to its distribution's default (`DNSSEC=no`) in a drop-in.

- **Another account of a UTM VM writes in a read-write host folder.** UTM's 9p share is mounted
  with the folder's mode on the computer (0755) and handed to the VM's SSH user, so another account
  in its group was refused (`Permission denied`). A Linux
  VM's read-write host folders are now made group-writable at each `vagrant up` (the
  `host_folders` provisioner), as VirtualBox's are; the folder's mode on the computer is untouched.

- **A Linux VM keeps its addresses on the environment's networks when systemd-networkd restarts**
  (Vagrant on UTM and Hyper-V). The addresses were set with `ip` only, and networkd drops an
  address it didn't set when it restarts. Vagrant's hostname step restarts it on Debian and Ubuntu
  boxes right after the addresses are set, so a VM came up off its networks: machines couldn't
  reach each other and the checks failed. The addresses are now networkd's own too
  (`/etc/systemd/network/05-isoloom-env-net-<n>.network`, matched by MAC).

- **On VMware Desktop, each adapter on the environment's networks has a fixed PCI slot (#284).**
  Without `ethernet<n>.pcislotnumber`, VMware picked a slot as Vagrant added an adapter: the
  guest's interfaces took other names when the second network's was attached, or at a boot after
  a shutdown, and Vagrant's SSH session closed. Each adapter after the box's own now has a slot of
  its own (192, 224, 256, then their next functions).
- **VMware Desktop shares the computer's folders again (`host_folders`) with Vagrant 2.4.9.**
  Vagrant checks a synced folder of an explicit type with `usable?(machine, true)`, which
  vagrant-vmware-desktop 3.0.5 defines with one argument: `vagrant up` stopped on an
  `ArgumentError`. VMware's folders now carry no type, with `allowed_synced_folder_types` set to
  `[:vmware]`, so Vagrant picks VMware's own by the one-argument check.

- **A VM on libvirt starts even where another network holds its network's block.** vagrant-libvirt
  looks a private network with an address up by its block first: on a computer where another
  network already had the block (another copy of the environment, another environment on the same
  block, one a run left behind), it made no network of the Vagrantfile's name and the VM didn't
  start ("Network not found"). Each network is now `veryisolated` (`libvirt__forward_mode`), looked
  up and made by its name, the VMs on it alone, no address of the host on it and no way out through
  it, as on VirtualBox and Hyper-V; a network that serves a network boot keeps the host's address
  there for its DHCP and TFTP.

- **Proxmox refuses `nested_virtualization` on an arm64 VM (#324),** whose CPU QEMU emulates, so it
  can't nest.
- **A Linux VM mounts its `tmpfs` entries (#322),** in fstab and at once (or remounts a path that
  is one already), where the VM targets wrote nothing for them; a Windows machine's `tmpfs` is
  refused at validation.
- **A secret's source and a device of the wrong kind say what they take (#320),** where they were
  refused with "data did not match any variant of untagged enum": a source is one store
  (`{ env }`, `{ file }`, `{ vault }` or `{ sops }`), a device a path, `host:guest[:permissions]`
  or `{ host, guest, permissions }`, and a misspelt key is named as such.
- **An external machine's run and playbook steps get its inputs (#316),** through the task's
  `environment` read from where Ansible runs (`lookup('ansible.builtin.env')`).
- **An external machine's `files[].secret` and `files[].input` are refused (#317),** as on Proxmox
  and ESXi: nothing delivered them there, though the backend said a runner would.
- **Two `isoloom generate` runs in one project at once no longer fail each other (#297):** each
  writes its fresh copy of a file under a name of its own before renaming it into place, where they
  shared one and could remove or rename the other's half-written copy.
- **A Windows machine's command healthcheck runs in a PowerShell of its own (#290),** as Linux runs
  it in `sh -c`. The Ready step pasted the test into its own script: an `exit 1` ended the
  provisioner at once, an `exit 0` ended it before the ready file was written, a cmdlet-only test
  (`Test-Path`) never passed, and the timeout was ignored. It passes now when the child exits 0
  and the command's last output isn't `$false`, and the child is stopped after the timeout.
- **An external machine's `environment`, `sysctls` and `ulimits` are refused at validation (#311),**
  naming the field and pointing to the environment's own provisioning, where they were dropped
  without a word. An environment variable set from an input is still taken.
- **An instance that would wrap a Docker block onto another is refused (#305):** instance 9 of
  `10.250.0.0/24` became `10.3.0.0/24`, a block another network or instance may hold; it now fails
  with `isoloom_spec::Error::InstanceDocker`.
- **`/data` and `/DATA` are two mount points on a Linux machine (#304):** the duplicate-mount
  check folds case for Windows drives only.
- **The schema's `vlans:` keys are exactly 1 to 4094 (#306),** as validation takes them.
- **A catalogue copy's source written `{{with.root}}/`, without spaces, is taken (#310).**
- **A Kubernetes container's command, arguments and environment values reach it as written
  (#300).** The kubelet expands `$(VAR)` in them, so `pa$$word` arrived as `pa$word`; every `$` is
  doubled now, so it expands nothing. Probe commands, which it doesn't expand, are left as they are.
- **An environment value reaches every format as it is written (#315).** An unquoted `1.10`,
  `0x10` or `1e3` was read as a number and written back as `1.1`, `16` or `1000`, through the
  spec, `-s` overrides, written-back specs and profiles; it keeps its text now, and Compose,
  Kubernetes, Vagrant and Proxmox write it as text.
- **`--profile` takes the inputs of a spec that declares them as a map (#312).** With
  `inputs: { FLAG: { sensitive: false } }`, every input a profile gave was "not one of the spec's
  inputs", and every command with that profile failed.
- **A Linux VM keeps every environment variable when one value has several lines (#302).** Such
  a value broke systemd's `DefaultEnvironment`, and every service lost every variable. systemd
  now reads the line breaks escaped (`\n`), and a value of several lines reaches logins through
  `/etc/profile.d/90-isoloom-environment.sh` instead of `/etc/environment`, which can't hold it.
- **`isoloom import vagrant` and `isoloom import terraform` read a box or a cloud image's OS with
  its version and family (#303):** `ubuntu/jammy64` drafts Ubuntu 22.04, `windows-10` Windows 10,
  and Rocky, CentOS, Alpine and Fedora boxes their family; a shell provisioner's `args`, `env`,
  `privileged` and `run` are noted in the draft instead of dropped.
- **A Windows machine's reprovision no longer runs its setup again, and its unpack no longer
  fails on a running command (#289).** The setup mark and the command script lived in
  `C:\isoloom`, the project folder, which every unpack replaces: the mark was gone and the setup
  ran again, and the command's task, working in that folder, made its removal fail. Both now live
  in the state folder (`C:\ProgramData\isoloom`), and the unpack stops Isoloom's scheduled tasks
  before it replaces the project (the command's step starts its task again).
- **A machine's address, `ulimits` entry or `healthcheck.test` of the wrong kind says what the
  field takes (#314)** (`` `300` isn't the last number of an address: 0 to 255 ``), where the spec
  was refused with "data did not match any variant of untagged enum". A ulimit written
  `{ soft, hard }` now refuses a key it doesn't know.
- **A counted machine whose clones run past `.255` on a network is one problem at that network
  (#313),** saying why, where the spec was refused with a raw "untagged enum" error from the
  parser.
- **`isoloom import compose` drafts a host folder read from the shell as a folder, and says when a
  variable is set from another one (#301).** A short volume `${DATA:-./data}:/path` was split on
  the `:` inside `${...}` and drafted as a named volume `-./data}`, so the draft didn't validate;
  it is split outside `${...}` now, and a source read from the shell or on a Windows drive is a
  host folder. `KEY: ${OTHER:-default}` drafted the input `OTHER` under its own name with no word
  that the container never gets `KEY` nor the default: such an entry now gets a "changed" note.
- **VMs of one network started at once on QEMU share one hub.** Vagrant starts QEMU's VMs in
  parallel: two could each find no hub and start one, the second failing on the ports or
  stopping the hub the first VM had just connected to. A network's hub is now started, joined and
  stopped under a lock of its own (`<network>.lock` beside its record).

- **A Windows machine's reprovision no longer runs its setup again, and its unpack no longer
  fails on a running command (#289).** The setup mark and the command script lived in
  `C:\isoloom`, the project folder, which every unpack replaces: the mark was gone and the setup
  ran again, and the command's task, working in that folder, made its removal fail. Both now live
  in the state folder (`C:\ProgramData\isoloom`), and the unpack stops Isoloom's scheduled tasks
  before it replaces the project (the command's step starts its task again).
- **A problem with a box set through a group's or a counted machine's override is reported at
  the key it is written under (#292).** A VM image, an LXC flag or an existing host taken from
  `overrides.<target>.machines.<group>` was reported at the machine's own name
  (`overrides.vagrant.machines.dc1.box` for a box written under the group `windows`), a path that
  doesn't exist in the spec; the Proxmox and cloud image, `lxc` and `ssh` paths did the same.
- **No line of a machine's text ends the here-document that writes it (#293).** The scripts
  Isoloom renders fed text it doesn't choose (a machine's command and environment, the spec's
  nftables rules, the inventory, a check script) to `cat` through here-documents with fixed
  terminators (`COMMAND`, `NFT`, `INV`, `NET`, `ISOLOOM_SETUP`, `ISOLOOM_EOF`...): a line equal to
  the terminator ended the document early, and the rest ran as root shell. The terminator is now
  picked so that no line of the text is it; the rendered files keep their terminators otherwise.

## [2.1.9] — 2026-11-12

### Fixed

- The vagrant run manifest's `status` step gets more time on Hyper-V (60 s plus 30 s a VM) and
  VirtualBox (40 s plus 20 s a VM), as on ESXi, where each asks the hypervisor once per VM: on a
  loaded or nested Windows host a two-VM environment's `vagrant status` printed nothing for the
  25 s the local providers get, and the runner stopped it as stuck.

## [2.1.8] — 2026-11-12

### Fixed

- **A local `docker-vm` start moves a preferred port that is already taken, as the other
  targets do.** The VM forwards each published port from a host port the runner picks, but the
  run manifest marked every port `fixed`, so the runner picked none. A start whose `publish`
  number another environment's VM or any program held was then refused `port_in_use`. The Cyber
  CTF launcher's rig hit this on macOS with QEMU (#254).

  The local manifest now keeps each port's planned mode (`ephemeral` unless the spec fixes it)
  and declares `ISOLOOM_PUBLISH_FIXED`, which keeps a port's own number when it is free. On
  Proxmox and the clouds, where the ports answer at the VM's own address, they stay fixed.
- **`docker-vm` boots on VirtualBox on an Apple Silicon Mac.** Its VM asked for the VBoxVGA
  graphics controller on every host, for its saved state. VirtualBox's Arm platform can't build
  that controller ("Failed to construct device 'vga' instance #0 (VERR_PGM_RAM_CONFLICT)"), so
  the VM never started there (#253).

  The Vagrantfile now asks for it on an x86 host only. An Arm host keeps VirtualBox's default
  controller, as the `vagrant` target's VMs do.

## [2.1.7] — 2026-11-12

### Fixed

- **An environment on QEMU is destroyed even when its network's hub goes first.** The hub's
  stop read the hub's pid, signalled it, then deleted its pid file and record if they were still
  there. QEMU removes its own pid file as it exits, and Vagrant destroys QEMU's VMs in parallel,
  so the hub or its pid file could be gone between those steps. The destroy then failed with
  "No such file or directory @ apply2files - …/isoloom-qemu-hubs/app.pid (Errno::ENOENT)". The
  Cyber CTF launcher's rig hit this on Debian 13, destroying an environment after an attack box
  had joined its network and left it again (#252).

  Now a hub that has already exited is no error, and its files are removed if they are still
  there.

## [2.1.6] — 2026-11-12

### Fixed

- **The `vagrant` run manifest's tool check asks for `mkisofs` where QEMU needs it.**
  vagrant-qemu gives a VM on a network its settings in a cloud-init seed, an ISO that Vagrant
  builds with `mkisofs` on Linux. The check listed only `qemu-img` for QEMU, so on a Linux host
  without `mkisofs` it passed, and `vagrant up` then failed at the first VM ("The executable
  'mkisofs' Vagrant is trying to run was not found in the PATH variable"). The Cyber CTF
  launcher's rig hit this on Ubuntu 24.04 (#251).

  The manifest now lists `mkisofs` (`mkisofs -version`) for the `qemu` provider on Linux hosts
  whenever a VM is on a network, so a run without it is refused before anything is created. Debian
  and Ubuntu ship it in `genisoimage`. On macOS, Vagrant uses `hdiutil`. `docker-vm`'s VM has no
  private network on QEMU, so it needs no seed.

## [2.1.5] — 2026-11-12

### Fixed

- **A Compose lab that keeps a volume no longer leaves its containers' anonymous volumes behind.**
  A lab with a `persistent: true` volume went `down` without `--volumes`, so the persistent one
  survived, but so did each container's anonymous volume (an image's own `VOLUME`, such as
  MySQL's data directory), one more at every start and stop. The Cyber CTF launcher's rig counted
  six after one lab's tests. The run now removes the containers first with their anonymous
  volumes (`rm --stop --force --volumes`, a new `anonymous-volumes` step of `lifecycle.down`),
  which never takes a named one. The persistent volume is still kept, and the environment's other
  named volumes still go by name. A lab that keeps no volume goes `down --volumes` as before.

## [2.1.4] — 2026-11-12

### Fixed

- **Every account of a VM on QEMU writes its read-write host folders, as on the other
  providers.** vagrant-qemu's virtiofsd maps only its guest user and group, 1000
  (`--translate-uid map:1000:<your uid>:1`, and the same for the gid). An unprivileged virtiofsd
  refuses every other id, so another account of the VM got `Operation not permitted` writing the
  folder whatever its permissions said. The Cyber CTF launcher's attack box `player` (uid 1001,
  in group 1000 of a `drwxrwxr-x 1000:1000` share) couldn't write `/shared`, and root in
  `docker-vm`'s VM was refused the same way. QEMU's block now sets the ids vagrant-qemu maps
  (`virtiofs_guest_uid` and `_gid`, 1000) and, where the virtiofsd vagrant-qemu starts translates
  ids (1.13 or later, `--translate-uid` in its `--help`, as vagrant-qemu checks), squashes every
  other guest uid and gid to your user and group (`squash-guest`, in two ranges either side of
  1000, so they never overlap vagrant-qemu's map). An older virtiofsd gets no new argument and
  starts as before. Files another account creates there are yours on this computer (#248).

## [2.1.3] — 2026-11-12

### Fixed

- **A VM that joins a running environment on QEMU no longer cuts the others off its network.**
  2.1.1 kept a network's running hub only for exactly the VMs it started with. One VM more (the
  Cyber CTF launcher's attack box, added to a running lab) gave every VM of the network new ports,
  and the hub was restarted on them. A VM already running stayed connected to the old hub, since
  QEMU's socket netdev doesn't reconnect, so it was off the network for good: the attack box
  reached nothing ("No route to host" to `web`). A hub now starts with 4 spare ports beyond its
  VMs'. A VM that joins its network while it runs takes one, the others keep theirs, and the hub
  runs on. A hub with no spare port left for a VM that joins, such as one 2.1.1 or 2.1.2 started,
  is never restarted under its VMs: the VM's start is refused, saying to destroy the environment
  and bring it up again. The hub's record (`.vagrant/isoloom-qemu-hubs/<network>.ports.json`) now
  holds its ports by VM (`vms`) and its spare ones (`spare`). A hub stops once the last of the VMs
  it has served is destroyed, those its record holds included (#247).

## [2.1.2] — 2026-11-12

### Fixed

- **The Windows binary starts on a Windows without the Visual C++ Redistributable.** The release's
  `isoloom.exe` imported `VCRUNTIME140.dll`, so a Windows that never installed it (a fresh install,
  a clean virtual machine) couldn't start it: exit `0xC0000135`, a DLL not found. GitHub's Windows runners have the redistributable, so the release's install checks
  passed. The release now links the C runtime in (`-C target-feature=+crt-static`), and the build
  fails when the executable still imports `VCRUNTIME*.dll` or `MSVCP*.dll`; CI checks the same on
  every push.

## [2.1.1] — 2026-11-12

### Fixed

- **Two copies of one environment run side by side under QEMU.** Each network's hub listens on
  host ports, and those were one block from a hash of the environment's name, the same for every
  copy: with one `solo-web` running, a second one's start failed (`QEMU: the hub of network app
  didn't start`, its log `can't bind ip=127.0.0.1 to socket: Address already in use` on 39761). The
  Vagrantfile now picks the ports when Vagrant reads it (`IsoloomQemu.ports`), for its own folder:
  each one free on the host, looked for from a point of the folder's path, so two copies start far
  apart and a port something else holds is passed over. A hub records its ports
  (`.vagrant/isoloom-qemu-hubs/<network>.ports.json`) and keeps them while it runs; one folder
  gets the same ports from one run to the next while they stay free. A hub running on other ports
  (its VMs changed, or an older Vagrantfile started it) is restarted on the new ones before a VM
  of its network starts, and a hub is only taken to run (and stopped) when the process its pid
  file names is that hub. `QEMU_HUBS` holds the picked ports, by network and VM, as before.
  Their links read the port from it, so a QEMU VM's boot digest changes once: a runner reloads a
  running one after the upgrade.
- **The run manifest says which format a runner downloads a box in.** The step before `vagrant up`
  is `vagrant box add <box> --provider <format>`, the format the provider boots: its own name, but
  `libvirt` for `qemu` (vagrant-qemu boots libvirt-format boxes). It said the provider, and a
  runner following it downloaded a QEMU environment's box twice (Isothrum/isothrum#71). The type's
  doc, the committed schema and [the run manifest](https://github.com/isoloom/isoloom/blob/v2.1.1/docs/reference/run-manifest.md) say so; the
  manifest itself is unchanged.

## [2.1.0] — 2026-11-11

### Changed

- **A container runs on the Docker host's own architecture unless its spec pins one.** Every
  container, and the job that copies Isoloom's probe into it (`isoloom-probe-amd64`), was pinned
  to `linux/amd64`, so an Arm host without x86 emulation (an Arm Linux runner, a VM on an Apple
  Silicon Mac without Docker Desktop) ran nothing: `exec format error` on the probe before any
  machine started, and a multi-architecture image was pulled for the wrong CPU. A container is now
  pinned to a `platform` only when its spec writes `hardware.arch` (on the machine, a group or
  `common:`), or when its catalogue image is published for one architecture only; every other one
  carries no `platform:`, and Docker pulls or builds the host's own. The probe job is the host's
  (`isoloom-probe`); a pinned architecture's (`isoloom-probe-<arch>`) runs the host's busybox
  first and, on a host that can't run it, fails saying which machines need `linux/<arch>` and how
  to turn its emulation on (Docker Desktop has it; on Linux, QEMU's registered with binfmt),
  instead of the engine's `exec format error`. Kubernetes selects a node's architecture only for
  a pinned machine, and the run manifest's `arch` of a container is absent when it isn't pinned
  (the contract's field was already optional). A VM, a box and a cloud instance still default to
  `amd64`. `isoloom_spec::model::Machine::platform` and `isoloom_plan::MachinePlan::platform`
  carry the pin; `isoloom_spec::syntax::Spec::writes` and `Spans::contains` say whether a spec
  writes a field. The `segmented` example no longer pins its cache to `amd64`.

### Fixed

- **A Compose start no longer asks a registry for an image the environment builds.** A machine's
  `setup:` jobs (`isoloom-init-<machine>-<n>`) ran the image the machine builds with `image:`
  alone, so the start's `docker compose pull --ignore-buildable`, which leaves the machine itself
  out, asked a registry for that name and failed the start (`Get "http://localhost/v2/":
  connection refused`, or `pull access denied`). A job now carries the machine's `build:` too, so
  the pull leaves it out and `up --build` builds the image once for both.
- A read-write `host_folders` folder in a VirtualBox VM is group-writable (`dmode=0775`,
  `fmode=0664`): Vagrant mounts it as the VM's SSH user with the folder's mode on the computer
  (a home folder's 0755), so no other account of the VM could write there.

## [2.0.0] — 2026-11-11

**2.0.0** removes library API and refuses a few specs 1.x took.
[Migrating to 2.0](docs/guide/migrating-to-2.0.md) says what to change.

### Highlights

- **Breaking:** the run manifest is `manifest_version: 1`, frozen with a compatibility policy;
  a runner built for 1.x's version 0 refuses it.
- **Breaking:** the `dvwa` and `juice-shop` catalogue entries are removed, and machine names
  starting with `isoloom-` are refused.
- **Breaking:** Kubernetes publishes a port as a ClusterIP Service by default, and its pods run
  under the Pod Security Standards' `baseline` level, which their namespace enforces.
- **Breaking (library):** many items of every crate are removed or crate-internal; the supported
  API is `isoloom-spec`, `isoloom-targets` and `isoloom-manifest`.
- Signed release binaries for Linux, macOS and Windows, with `SHA256SUMS`, a Sigstore signature,
  build provenance and a CycloneDX SBOM; `install.sh` and the GitHub Action check every download.
- `constraints.ca_certificates` (a corporate CA), a `tags:` map for cost allocation,
  `isoloom check --quiet` and `--json`, and a `.isoloom/.gitignore` for the tools' state.
- `isoloom generate` removes the files it no longer writes, and `isoloom check` reports them.
- Graphical consoles: each VM's screen in the run manifest (VNC or RDP on the loopback, or why
  none), turned on in the Vagrantfile, Proxmox's through its API, a cloud Windows VM's Remote
  Desktop through an SSH tunnel.

### Breaking

- **Breaking: the `vagrant` target has no UTM provider.** `vagrant_utm` gives a VM no private
  network (it only forwards ports), and every machine of an environment is on one, so UTM could
  run no environment's VMs: the column showed ✗ in every row and still sat at tier 2. The
  Vagrantfile has no `utm` block, the run manifest offers no `utm` provider, and `refusal_on(…,
  Some("utm"))` says so. UTM keeps running `docker-vm`'s one VM.
- **Breaking: `isoloom generate` stops on a template or a copied check script it can't read**, with
  the read error, instead of writing files that failed later and said to run `isoloom generate`.
  `isoloom validate` still lists a missing one as a problem.
- **Breaking: every VM target refuses a Windows machine whose name is over 15 characters**, the
  clouds included: `cloud-vm` cut it to its first 15 characters, so `windows-server-01` and
  `windows-server-02` both became `windows-server-`.
- **Breaking (library): the contract's names are `isoloom_manifest::contract`'s.** The output
  folder, the reserved prefix, the controller, the cloud tags, the variables a Vagrantfile reads,
  the secrets folder and its mark are defined there once; `isoloom_render::OUTPUT_DIR`,
  `isoloom_targets::OUTPUT_DIR`, `isoloom_render::controller::NAME`,
  `isoloom_render::secrets::DELIVERED` and `isoloom_spec::validate::RESERVED_PREFIX` are removed.
- **Breaking (library): the runner's variables are `isoloom_manifest::contract`'s too.** The
  derived checks' switch is `contract::DERIVED` (`isoloom_plan::checks::DERIVED` and
  `isoloom_render::run_manifest::DERIVED` are removed), a secret's variable
  `contract::secret_variable`, which starts with `contract::SECRET_PREFIX`
  (`isoloom_spec::model::secret_variable` is removed), and the access machine's image and box
  variables `contract::ACCESS_IMAGE` and `contract::ACCESS_BOX` (were
  `isoloom_manifest::access::IMAGE_ENV` and `BOX_ENV`). Their values are unchanged.
- **Breaking (library): the address blocks are `isoloom_spec::net`'s** (`Cidr`, `Cidr6`,
  `PRIVATE`, `IPV6_PREFIX`, `docker_cidrs`), no longer under `validate`, and `Cidr` and `Cidr6`
  keep their fields private: build one with `Cidr::new`, `parse`, `enclosing` or `ALL` (read it
  with `base`, `address`, `prefix`, split it with `halves`), a `Cidr6` with `Cidr6::new`. The
  addresses Isoloom reserves in a network's block (`host`, `gateway`, `gateway_octet`, `tool`,
  `controller`, `router`) are `isoloom_spec::net::NetworkBlock`'s, a /24 to /29 block
  (`NetworkBlock::new`, `parse`, `enclosing`), not `Cidr`'s, and `tool` is `None` past the
  block's host addresses.
- **Breaking (library): the plan carries each network's `NetworkBlock`** (`NetworkPlan::cidr`
  and `declared_cidr`, `OutsideNetwork::cidr`, `Environment::block`), parsed once, not its text;
  `isoloom_plan::addressing::netmask` is removed. `MachinePlan::os` is private: a VM's OS is
  `isoloom_plan::Vm::os` (`Environment::vms`, `vm`).
- **Breaking (library): `ComposeBackend` is `ComposeBackend::DOCKER` or `HOSTED`**, its target
  private; `isoloom_compose::guest` takes how the VM's way in gets root (`AsRoot`), and
  `isoloom_terraform::cloud_docker_manifests` a guest per `AsRoot`.
- **Breaking (library): `isoloom_plan::Environment::build` and `Lab::plan` return a
  `Result`**, whose error, `isoloom_plan::PlanError`, says why a spec can't be planned: a
  machine whose configuration has steps its OS's family can't carry (lowering refuses those
  first).
- **Breaking (library): a rate is `isoloom_spec::net::Rate`**, read once by one grammar
  (`Rate::parse`, `RateError`) for a machine's `rate_limit` and a network's `tc.rate`:
  `MachinePlan::rate_limit` is an `Option<Rate>` (its text form is the rate as written, its
  `megabytes_per_second` what Proxmox takes), and `isoloom_plan::links::megabytes_per_second` is
  removed. A `rate_limit` that isn't a rate is `PlanError::RateLimit`.
- **Breaking: the `external` target writes no `machines.json`**: no runner read it.
- **Breaking: Isoloom's own router and controller take Isoloom's names on Proxmox, ESXi and the
  clouds.** A lab machine named `router` or `controller` wrote a second
  `proxmox_virtual_environment_file` of the same name (invalid Terraform), and on ESXi and the
  clouds a second VM, snippet or cloud resource of the same name. Their snippets, VMs and cloud
  resources are named `isoloom-router`/`isoloom-controller` now (`iso<slot>-isoloom-router`,
  `<env>-isoloom-controller`; Terraform labels `isoloom_router`, `isoloom_controller`), as their
  run-manifest machines already were, and the `checks` output names the controller
  `isoloom-controller`. A lab applied with 1.x has them under the old names: the next `terraform
  apply` destroys and re-creates them.
- **Breaking: an access machine left to the runner needs the runner's image table.** An
  `access: true` machine with no `os` and nothing to run takes its forms from the image table's
  `access:` (`isoloom generate --images`, the defaults' `images:`). Without one, the VM targets
  (Vagrant, Proxmox, ESXi, the clouds) wrote no VM for it, and on Proxmox and the clouds no run
  manifest entry either, while every other machine's hosts file still listed it; Docker wrote its
  service with no image, which `docker compose --profile access` refuses. A target the table gives
  none of the form it runs now refuses the lab at `machines.<m>.os` (`isoloom targets` says why,
  given the same `--images`),
  and `isoloom validate` warns when the table gives none at all. Give the machine `os: debian@12`,
  or pass a table with `access: { docker: <image>, vm: <os> }`. The `corp-ad-basics` example's
  access machine is `os: debian@12` now: an on-demand VM on Vagrant, a VM on Proxmox and ESXi, a
  container on hybrid. `isoloom_targets::Lab::missing_form` says why a target can't run a lab at
  all, the image table included.
- **Breaking: what Isoloom names beside a machine is under `isoloom-`, which no machine takes.**
  The check runner of the networks' position is `isoloom-networks` (its script
  `checks/isoloom-networks.sh`, its run-manifest step `check-isoloom-networks`, its Compose
  service `isoloom-check-isoloom-networks`, `resolved.json`'s `checks.positions[].position`; was
  `networks`), a machine's `exec` checks' runner `isoloom-exec-<machine>` (`checks/isoloom-exec-<machine>.sh`,
  step `check-isoloom-exec-<machine>`; was `exec-<machine>`), and a machine's published ports'
  Kubernetes Service `isoloom-<machine>` (was `<machine>-published`). A machine named `networks`,
  `exec-web` or `web-published` took one of those names: `generate` stopped (`wrote … twice`) or
  Kubernetes kept one of two Services silently. A machine's name may now be 55 characters (was
  53), `isoloom_spec::validate::MACHINE_NAME_MAX`.
- **Breaking (runner): `project.archive` leaves Isoloom's outputs out but `with.outputs`.** The
  action's new optional `with.outputs` names the outputs the guest reads (paths from the project,
  separated by spaces; `.isoloom/docker .isoloom/configure` for a Compose VM); the archive follows
  `isoloom_manifest::ignore::Rules::for_copy(<.isoloomignore>, <outputs>)`, which also leaves out
  version control and the tools' state at any depth. A runner that took every output in copied
  other targets' Terraform state into the guest. The tools' state patterns are
  `isoloom_manifest::ignore::{TERRAFORM_STATE, VAGRANT_STATE}`.
- **Breaking: no Terraform set-up writes a machine's login into `.isoloom-reach/`**, which no
  runner read: a runner delivers a machine's secrets once its guest delivery's `during_step` has
  succeeded, else once `up`'s steps all have, from the module's outputs. 1.x's
  `isoloom_render::secrets::REACH_DIR` is removed, not moved, so is the tools' state pattern for
  it, and `.isoloom/.gitignore` and the project's copies no longer name `.isoloom-reach/`. The run manifest's `during_step` says
  so (it said the runner delivered while the step ran).
- **Breaking: `cloud-vm` refuses secrets on a Windows machine** on AWS and Azure: its set-up runs
  over WinRM during Terraform's apply and waits for its secrets, which the runner delivers only
  once `up`'s steps are done, so the set-up timed out. Give such a machine its secret another way,
  or run it on `vagrant`.
- **Breaking (library): `Manifest::validate` refuses a name twice in any of the manifest's lists**
  (machines, networks, tools, params, secret slots, outputs) with one error,
  `isoloom_manifest::Error::Duplicate { list, name }` (code `duplicate`), which replaces
  `Error::DuplicateMachine` (`duplicate_machine`). Two networks, tools, params or secret slots of
  one name were taken.
- **Breaking: a lab machine's role in the run manifest is `member`** (was `target`, which the
  manifest's top-level `target` names a target with): `machines[].role: member`,
  `isoloom_manifest::Role::Member` (was `Role::Target`). `resolved.json` says `member` too, and
  is `resolved_version: 5`. The schema's title says version 1 (it said 0).
- **Breaking: Isoloom's own Compose services all start with `isoloom-`**: a machine's route
  sidecar is `isoloom-routes-<machine>` (was `<machine>-routes`) and its `init` jobs
  `isoloom-init-<machine>-<n>` (was `<machine>-init-<n>`; their run-manifest steps
  `job-isoloom-init-<machine>-<n>`). A machine named `web-routes` or `web-init-1` replaced `web`'s
  sidecar or job in the Compose file, silently; the prefix is the one a lab's machines can't take.
- **Breaking: a published port's output is named `<machine>__<port>`** (`web__portal`, was
  `web_portal`), in snake case. Joined by one `_`, two ports could take one name (`web-admin`'s
  `ui` and `web`'s `admin-ui` were both `web_admin_ui`) or a Terraform output's (machine `ssh`'s
  port `user` was `ssh_user`), and the run manifest listed both. A machine's name has no `--`, so
  the names can't meet now, and `Manifest::validate` refuses an output named twice
  (`Error::Duplicate`, `duplicate`).
- **Breaking: the run manifest is version 1, and stable.** `manifest_version` is `1`; a reader
  refuses `0`. The schema is `schemas/run-manifest-v1.schema.json`, its `$id` (and each
  manifest's `$schema`) the committed file on `main`
  (`https://raw.githubusercontent.com/isoloom/isoloom/main/schemas/run-manifest-v1.schema.json`).
  The schema and the crate state the compatibility policy (`isoloom_manifest::COMPATIBILITY`):
  within a version only optional fields are added; removing or renaming a field, changing its
  meaning, or adding a value a runner must act on bumps the version.
- **Breaking: images the project builds are tagged `localhost/isoloom/<environment>-<machine>`**
  (was `isoloom/<environment>-<machine>`, a name in someone else's Docker Hub namespace).
- **Breaking: a Kubernetes published port is a cluster-internal Service** (`isoloom-<machine>`),
  reached with the `kubectl port-forward` the manifests' header and the chart's notes give; no
  public `LoadBalancer` is opened. Pods run under the Pod Security Standards' `baseline` level,
  which the namespace enforces (`privileged` when a machine is privileged or sets a sysctl
  outside the safe set): the runtime's seccomp filter, no privilege escalation, capabilities
  dropped but those a root process of a stock image needs (no `NET_RAW`), Isoloom's busybox
  helpers as `nobody`. Each machine's CPU and memory are limited to its size (a container's
  default, 1 CPU and 512 MiB, when it declares none), and it reserves what it declares, else
  100m and 128 MiB.
- **Breaking: `proxmox_insecure` defaults to `false`**: the Proxmox API's certificate is
  verified unless the operator passes `proxmox_insecure=true`.
- **Breaking: renamed examples and fixtures, neutral words.** `examples/pivot-dmz` is
  `examples/dmz-jump` (its user machine Debian 12, not Kali); the run-manifest fixtures'
  `flag-portal` and `flag-vm` are `web-portal` and `web-vm`, their `CTF_FLAG_MAIN` input
  `DEMO_SECRET`; `fixtures/invalid/version-1` is `version-0`, beside a new `version-2`.
- **Breaking (library): the model's growing structs are `#[non_exhaustive]`** (`Spec`, `Machine`,
  `Network`, `DockerImpl`, `VmImpl`, `VmImage`, `Constraints`, `Proxy`, `Mirrors`), so a new
  spec key is a minor change: build them with `Spec::new`, `VmImpl::new` or `Default`, then set
  fields. `isoloom_render::configure::Configured::env` is new.
- **Breaking (repository): the development tasks that span repositories moved out**:
  `cargo xtask check-all`, `dev-link` and `host-setup` are the workspace repository's. The
  baselines are under `xtask/baselines/`, the validator image under `xtask/src/verify/`, the
  design examples under `crates/core/isoloom-plan/tests/spec-examples/`, the spelling list is
  `.typos.toml`.
- **Breaking: Isoloom's own Vagrant VMs are named after their define names**, under the
  `isoloom-` prefix a lab machine can't take: their display names (`<lab> - isoloom-controller`,
  `isoloom-router`, `isoloom-tool-shell`, `isoloom-docker-host` for the docker-vm and hybrid
  hosts; were `controller`, `router`, `tool shell`, `docker`, `containers`), the controller's
  check step (`check-isoloom-controller`, was `check-controller`) and its runner
  (`checks/isoloom-controller.sh`). A lab machine named `controller` with checks failed `generate`
  (one step id twice in the Vagrant run manifest), on `hybrid` its runner and the controller's were one file, the
  second replacing the first, and a machine named `router` or `containers` shared its VM name
  with Isoloom's. A backend writing two files at one path is now an error of the target.
- **Breaking: tags one cloud would merge or refuse are refused.** A key must start with a letter
  (Google Cloud's labels do: `9lives` failed at apply there); two keys equal but for case
  (`Team`, `team`: one tag on Azure) or one label once lowercased (`Cost.Center` and
  `cost_center`: one label on Google Cloud and Kubernetes, the second silently lost) are
  refused, and so are Isoloom's own keys in any case (`Managed-By`). Library: the tags' forms
  are `isoloom_spec::tags` (was `isoloom_render::tags`).
- **Breaking: `external` refuses a check its hosts can't run**: a project script or an Ansible
  playbook (an existing host has no copy of the project), and a check with no host to run from (no
  `from:` and no access machine). It wrote the runners without them, so they never ran, while the
  matrix showed ✓; the matrix now shows them refused there.
- **Breaking: `isoloom report services` is gone**: it was a hidden name of `isoloom report ports`.
- **Breaking (library): one rule says which targets can run a spec.** `Lab::not_possible(target)`
  gives the reason a target can't run it (`NotPossible`), and `Lab::possible` keeps the targets
  it gives none for; `isoloom_spec::targets` (`derive`, `effective`, `missing`, `mixed`) is
  removed, as it answered from the spec's forms alone, skipping the access machine and the image
  table, and offered targets the generator then refused.
- **Breaking (library): every target has a backend.** `isoloom_targets::backend` is total and
  `GenerateError::NoGenerator` is removed; `GenerateError::Instance` reports an instance that
  can't be made, not a refusal.
- **Breaking (library): `refusal_on` takes a cloud on `cloud-vm`** (`Some("aws")`), and
  `isoloom_vagrant::disk_refusal` is part of `provider_refusal`.
- **Breaking (library): `isoloom_spec::profile::list` returns a `Result<Listed>`**: the
  profiles' `names`, and the `skipped` files whose name isn't kebab-case.
- **Breaking (library): `isoloom_render::steps::Archive::File` is `Archive::Uploaded`** (the fixed
  `PROJECT_ARCHIVE`), beside `windows_project_unpack`.
- **Breaking (library): renamed items.** `isoloom_import::NoteKind::NotYet` is `NotInSpec`,
  `isoloom_catalogue::OsFamily` is `DistroName`, and `isoloom_spec::validate::kebab` is
  `isoloom_manifest::is_kebab` (at most `KEBAB_MAX`, 63, characters).
- **Breaking (library): render items no other crate uses are crate-internal**:
  `constraints::{trust_linux, trust_windows}`, `container::CHECK_RUNNER_PREFIX`,
  `HostSize::MIN_MEMORY_MB` and `windows::COMPUTER_NAME_MAX`.
- **Breaking (library): items nothing outside their crate used are crate-internal or gone.**
  `isoloom_spec`: `Spec::declares_input` (read `Input::sensitive` of `Spec::inputs`),
  `model::PUBLIC_RESOLVER`, `tags::{key_refusal, value_refusal}`,
  `defaults::{parse_set, override_spec}` (`load_profiled(dir, None, sets)` applies the sets;
  `override_spec_with` stays) and the root's `DEFAULT_MEMORY_MB`, `DEFAULT_DISK_GB` and
  `CONTAINER_DISK_GB`; `isoloom_targets::{CloudDockerBackend, DockerVmBackend, HybridBackend}`
  (`isoloom_targets::generate` renders a target); `isoloom_plan::routing::routes_ipv6`,
  `isoloom_plan::images::BUILT_IMAGE_PREFIX`, `isoloom_render::run_manifest::secret_source`,
  `isoloom_render::steps::ACCEPT_ENV_DIR` and `isoloom_render::powershell::UNTAR`;
  `isoloom_render::steps::WINDOWS_PROJECT_DIR` is removed (`isoloom_spec::windows::ISOLOOM_DIR`
  is the folder).
- **Breaking (library): `isoloom_spec::model::Spec::inputs` is a list of `Input`** (its `name`
  and whether it is `sensitive`), and `Spec::plain_inputs` is removed.
- **Breaking (library): the plan's routes and IPv6 blocks are typed, worked out once.**
  `isoloom_plan::environment::Route::cidr` is a `NetworkBlock` and `Route6::cidr` and
  `Ipv6Plan::cidr` are `Cidr6` (were text a Windows VM's routes parsed again, dropping one that
  didn't parse); a VM's `Routes` and `Ipv6` steps carry its plan's `routes` and `routes6`.
  `Environment::address_on` and `router6_on` give an address on a network and the router's IPv6
  one from the plan's blocks, which the backends read instead of the spec's
  (`isoloom_plan::ipv6::router_address` is crate-internal). `isoloom_render::route_line` writes
  every `ip route replace`, and `isoloom_render::trunks::of_machines` keeps machines by name and
  spec. `isoloom_manifest::Cidr` converts from `isoloom_spec::net::Cidr` (`From`, through
  `Cidr::ipv4`) instead of through text.
- **Breaking (library): `isoloom_vagrant::provider_refusal` takes the planned `Environment`**
  (was the spec, which it planned again on every call). The plan's `Controller` has
  `keep_running`, and `Environment::default_position` and `checks_by_position` group the checks
  by the plan's roles.
- **Breaking (library): the plan carries what the backends read of the spec**: the inputs, the
  secrets, each machine's role, the tools with their addresses and the constraints
  (`Environment::{inputs, secrets, tools, constraints}`, `MachinePlan::role`);
  `isoloom_render::constraints::build_args` is removed.

### Added

- **The run manifest lists the boxes each Vagrant machine boots** (`machines[].native.boxes`):
  for each provider, the box, its version when pinned, its build when pinned (else the
  computer's), and the computer's architecture an entry is only for (the controller boots Debian
  on an arm64 computer). A runner can download them in a step of its own, with a download's
  rule, before `vagrant up` (`vagrant box add <box> --provider <p> [--box-version <v>]
  [--architecture <a>]`), skipping a box already there. The Vagrantfile and the list are written
  from one choice of boxes, and a test holds the list to the Vagrantfile and each of Isoloom's own
  VMs' boxes to a build for every provider and architecture.
- **A download is a step of its own, marked so in the run manifest** (`"download": true` on a
  step): a runner lets it run while it makes progress, with no ceiling, stops it once it shows none
  for its `timeout_s`, and reports that and its failure as a download's. Compose in a VM
  (`docker-vm`, on Vagrant and on Proxmox, and `cloud-docker`) pulls each start's images in such
  a step before the `up` (`pull-<step>`: the same project, file and pull policy, `pull --policy
  missing --ignore-buildable`, the `up`'s services and their dependencies), as Isothrum does for
  a Compose start on this computer; the `up` keeps its own limit, with nothing left to pull. Before,
  a slow image pull inside the VM ran under the start's 30-minute limit.
- **Graphical consoles in the run manifest.** A VM's machine lists its consoles
  (`machines[].consoles`): the protocol (`vnc`, `rdp`, or `none` with why), and where a runner
  finds each (`source`: libvirt's display, QEMU's monitor, VirtualBox's remote display, a port and
  password the runner chooses, Proxmox's API, an SSH tunnel), on the loopback only. The
  Vagrantfile turns them on: libvirt's VNC on `127.0.0.1`, QEMU's VNC on `127.0.0.1` with a
  display and a USB tablet (vagrant-qemu's defaults have no display), VMware's VNC server at the
  runner's port and password (`ISOLOOM_CONSOLES`), VirtualBox's remote display when the Oracle
  extension pack is installed. Proxmox's module outputs each VM's id (`vm_id_<machine>`) for its
  console; a cloud Windows VM opening 3389/tcp gets Remote Desktop turned on, reached through an
  SSH tunnel, and the module's sensitive `windows_password` output. Hyper-V, Parallels, ESXi
  and cloud Linux VMs say why they have none. `isoloom_manifest::{Console, ConsoleProtocol,
  ConsoleSource, ConsoleAccount}`, `Machine::console`, `Provider::id`,
  `contract::CONSOLES`, the errors `console_shape`, `console_twice` and `unknown_slot`, and the
  matrix's "Graphical consoles" table ([run manifest](https://github.com/isoloom/isoloom/blob/v2.0.0/docs/reference/run-manifest.md#graphical-consoles)).

- **`isoloom defaults` takes `--images` and `-s`**, as the commands that read the lab do, so it
  shows the image table's and the command line's layers with their sources.
- **The run manifest's `identity.terraform.gone`**: the errors a Terraform module's providers
  print for a resource of the state that is already gone, where its delete fails rather than
  counting it done, one per resource type, the instance's attributes written `{<attribute>}`
  (`{ "resource": "proxmox_virtual_environment_firewall_ipset", "error": "no such IPSet '{id}'" }`).
  When a destroy fails, a runner fills each with the attributes of each instance of that type the
  state holds, drops an instance whose text the destroy printed (`terraform state rm`), and
  destroys again. An optional field of manifest version 1 (`isoloom_manifest::GoneError`,
  `GoneText`).
- **Library: `isoloom_plan::Vm` and `Environment::vms`/`vm`**: a VM with its OS as a `str`;
  `Environment::inputs`; `isoloom_render::steps::AsRoot`, `project_unpack` and `Archive`;
  `isoloom_render::windows`; `isoloom_manifest::PathTemplate::project_archive`;
  `Capabilities::without`.
- **`isoloom import compose` maps a GPU reservation** (`deploy.resources.reservations.devices`
  with the `gpu` capability) to `hardware.gpus`, and notes every key under `resources` it doesn't
  read (`limits.pids`, the other reservations and devices) where it is.
- **CI runs the Terraform module tests (`cargo xtask tf-test`) and the fuzz targets' check
  (`cargo xtask fuzz --check`).**
- **`esxi` writes a run manifest** (`.isoloom/esxi/run.json`), Proxmox's own: Terraform makes
  the environment and sets its machines up (the runner gives it its slot and key, and the host's
  password as `TF_VAR_esxi_password`), the runner waits for every machine's ready file, seals the
  `internet: false` networks at the router and runs the checks, over SSH through the router. Its
  tools are Terraform, `ovftool` and `ssh`, from the host.
- `constraints.dns`: the site's resolvers (IP addresses), which the Proxmox and ESXi VMs naming
  none of their own, Isoloom's controller there and the Proxmox router's resolver ask instead of
  the public `1.1.1.1`, which a corporate network may block (it was written in four places with no
  way around it). The rule is one, `isoloom_spec::model::resolvers`.
- **`constraints.ca_certificates`**: the site's certificate authorities (PEM files in the
  project), trusted by every Linux VM (`update-ca-certificates`, `update-ca-trust`, else the
  OpenSSL bundle) and Windows VM (its root store) once the project is in, by every image
  Isoloom builds (before its steps), and mounted into every container at
  `/usr/local/share/ca-certificates/isoloom-<n>.crt`.
- **`tags:`** in the spec and the defaults (a file, `ISOLOOM_TAGS__<KEY>`,
  `-s defaults.tags.<key>`), each value text, or a number or `true`/`false` read as its text:
  cost tags on every cloud resource (AWS default tags, Azure tags, Oracle Cloud free-form tags,
  Google Cloud labels, its boot disks and private DNS zone included, DigitalOcean and Linode
  `key:value` tags) and every Kubernetes object (labels: the manifests, the checks' Jobs, the
  chart's templates and tests, and the `ConfigMap`s the kustomizations generate, which carry
  `app.kubernetes.io/managed-by: isoloom` too).
- **`.isoloom/.gitignore`**, written and listed like every generated file: Terraform's state,
  backups, cache, lock info and crash logs, Vagrant's machine folders and the runner's reach
  files stay out of version control; `.terraform.lock.hcl` is meant to be committed.
- **`isoloom check --quiet`** (only what fails) **and `--json`** (one result per file, then a
  summary).
- **`isoloom docs --cli`**: the command-line reference, `docs/reference/cli.md`, kept current by
  a test.
- **`isoloom schema` prints the committed schema**, the catalogue's `with:` rules included.
- **Tier evidence records the Isoloom version** whose files ran (`cargo xtask tiers record
  --isoloom`, this checkout's by default; `Run::isoloom`).
- Each published crate ships `LICENSE` and `NOTICE`; `cargo binstall isoloom` finds the release
  archives; the crates' homepage is the docs on GitHub.
- **Release binaries, signed.** A `vX.Y.Z` tag builds `isoloom` for `x86_64` and `aarch64` Linux
  (static, musl), `x86_64` and `aarch64` macOS and `x86_64` Windows, after the test gate and only
  when the tag is the workspace version. The release carries the archives (with the licences,
  `NOTICE` and the third-party licences), `SHA256SUMS`, a keyless cosign signature of it, a build
  provenance attestation of every file and a CycloneDX SBOM, with the CHANGELOG's section as its
  notes; then the published release is installed with `install.sh` and the Action and run. 1.x
  releases had no binaries. [Verify a release](docs/guide/verify-a-release.md).
- **Documentation by purpose** under `docs/`: guides (getting started, one per target, corporate
  networks, golden images, offline, CI, committing `.isoloom/`, remote Terraform state,
  troubleshooting), reference (configuration, tool versions, policies, examples), explanation
  (architecture, security considerations, determinism) and maintainer pages; `SUPPORT.md`,
  `GOVERNANCE.md`, `CODEOWNERS` and a Dependabot configuration.

- **`isoloom generate` removes the files it no longer writes, and `isoloom check` reports them.**
  A lab that stopped allowing a target (a Debian machine made Windows: `docker`, `docker-vm`,
  `cloud-docker`, `kubernetes` and four clouds' `cloud-vm`) kept that target's old files and
  `run.json`, and `check` passed. `generate` now lists what it wrote in `.isoloom/.generated` and
  removes a listed file it no longer writes (every target's under `.isoloom/`; with `--target`,
  that target's folder only), then a folder that leaves empty; `check` fails on such a file.
  Isoloom owns exactly the listed files: what a runner or its tools write there
  (`.terraform.lock.hcl`, `.isoloom-reach/`, `.vagrant/`) stays, and so does its folder. A list
  line that isn't a plain path under `.isoloom/` (absolute, or with `..`), or a file reached
  through a symbolic link, is an error before anything is removed, so a removal never leaves
  `.isoloom/`.
- **The library takes the person's regions like the image table** (`Lab::with_regions`, from
  `Defaults::regions`; `Environment::regions`), and says each cloud's built-in one
  (`isoloom_targets::default_regions`). Also: `isoloom_spec::MachineSize` (a machine's size in a
  form), `isoloom_render::run_manifest::{machine, resources}`,
  `MachinePlan::{reads_input, reads_input_file}`, `isoloom_plan::routing::forwarding`,
  `isoloom_render::esxi::guest_os`, `isoloom_terraform::hcl_quote` and
  `isoloom_targets::Error::Instance`.
- **`isoloom validate` shows the spec's warnings**: a daemon a recipe installs with no `service`
  step for it, a `seal: best-effort` machine. Each reads `! warning: <field>` with its reason and
  fix, and `--json` lists them under `warnings`; they never fail validation. They were worked out
  (`Lab::warnings`) but shown nowhere.
- **The run manifest says what each Vagrant VM takes only when it boots** (`machines[].native.boot_digest`):
  a digest of the VM's Vagrantfile configuration but its provisioners (synced folders and
  `host_folders`, networks, forwarded ports, size, provider settings), on `vagrant` and on
  `docker-vm`'s VM. Vagrant applies those only when a VM boots or reloads, so a runner updating a
  running run compares it with the digest the VM booted with and reloads the VM when it changed: a
  host folder added to a running `docker-vm` lab is then mounted, not an empty folder. Optional; an
  older manifest without it still reads.
- **A machine can mount a folder of the computer that runs the lab** (`machines.<name>.host_folders:
  [{ from, path, read_only }]`), both ways: what the machine writes there lands on that computer.
  `from` is relative to the project folder (it must exist), in the home folder (`~/work`) or
  absolute (the running computer's, unchecked, created when missing); `path` is an absolute path
  in a Linux machine, not inside Isoloom's own folders or the kernel's. On `docker`, a bind mount;
  on `vagrant`, each provider's own two-way shared folder (VirtualBox `virtualbox`, VMware
  `vmware`, Parallels `parallels`, UTM `utm`, QEMU `qemu_virtiofs` with `virtiofsd` on the host,
  libvirt `virtiofs`); on `docker-vm`, shared into its VM the same way, then bound into the
  container. Hyper-V (its only two-way folder, SMB, asks for a password at every `vagrant up`)
  and ESXi refuse it, QEMU a read-only one (whichever VM has it), and so does `docker-vm`'s Proxmox server, whose module
  isn't written then. Every target whose machines run elsewhere (`hosted`, `cloud-docker`,
  `kubernetes`, `proxmox`, `esxi`, `cloud-vm`, `external`) and `hybrid` refuse it
  (`host-folders` in the capability matrix). The Vagrantfile stops `vagrant up` on any provider
  that doesn't share the folders, one Isoloom doesn't know included, before creating the VM.
- **Kali on AWS `cloud-vm`.** `os: kali` boots Kali's own image from the AWS Marketplace, pinned
  to its product (the name alone could match a look-alike), logging in as `kali`, like any other
  OS of AWS's image table. An account may have to accept the image's terms on the Marketplace once.
- **Each `cloud-vm` machine has its `ssh_user_<machine>` output.** The runner signs in to a
  machine as `ssh_user_<machine>` (then `ssh_user`, then root); the modules only gave an
  `ssh_users` map, so on AWS a secret's delivery signed in as root and was refused.
- **`isoloom_manifest::CheckLine::parse`** reads a line a check runner prints
  (`isoloom-check/1`): the protocol's one reader, which a runner uses instead of a copy. It
  replaces `isoloom_plan::checks::{parse_line, Line}`.
- **`isoloom_manifest::Provider::plugin`**: the Vagrant plugin a provider needs, the one table
  the Vagrant backend writes into a manifest's providers and a runner can read without one.

### Changed

- **The Proxmox modules pin `bpg/proxmox ~> 0.116.1`** (was `~> 0.115.0`): from 0.116.1 a VM's
  delete finds the VM on whichever node of the cluster it is on before it reads its status, so
  Proxmox's answer that its configuration file doesn't exist means the VM is gone, which the run
  manifest's `identity.terraform.gone` relies on. 0.116.0 and 0.116.1 list no breaking change.
- **Refusals state the target's fact, never a roadmap**: no "comes later", "so far", "for now" or
  "yet" (arm64 and Windows on the clouds, the servers' gateways, Vagrant's bridges, the plan's own
  texts). The GPU, nested-virtualization, TPM and gateway refusals of the plan name no target and
  point at `isoloom matrix`: they talked about Vagrant on ESXi, and said Oracle Cloud gives GPUs,
  `vagrant/utm` nests and AWS gives a Windows VM a TPM.
- **A re-delivered project replaces the old copy on every VM**: a file deleted from the project
  stayed on a `cloud-vm` machine (and on the Proxmox and ESXi machines Terraform sets up).
- **An import draft names an unnamed network `net`**, not `lab`; Vagrant's Windows VMs log their
  "environment network".
- **The cloud refusals state each cloud's fact.** DigitalOcean and Linode refuse arm64 because
  they have no arm64 droplets or plans, not as something that comes later; `cloud-docker`'s arm64
  refusal says every cloud's Docker host is x86-64 instead of naming AWS's Graviton; the
  one-network refusal says "an instance", not DigitalOcean's "droplet".
- **CI builds the Isothrum runner only at a pinned ref**: `ISOTHRUM_REF` is a release tag or a
  commit SHA, never a branch (`.github/scripts/isothrum-ref.sh`); it no longer falls back to
  `main`. Unset, CI's Compose real runs are skipped (the jobs that need `isoloom` alone still
  run) and the real-host workflows fail before building.
- **`isoloom_manifest::COMPATIBILITY` is the document's**, and the crate says what it means for
  its Rust types: they mirror the document and stay exhaustive, so a new optional field (a minor
  release) is a new struct field; building them by hand isn't part of the library promise, as
  for the spec model ([policies](docs/reference/policies.md#what-is-stable)).
- **Step timeouts count time without progress**: the manifest's `timeout_s` and
  `provider_timeout_s` say so (a step stops after that long without new output, or at six
  hours, or the limit when longer), which a runner follows.
- **Helper images pinned by digest**: `curlimages/curl:8.22.0`, `busybox:1.37.0-musl`, and
  `alpine:3.24` in place of the unsupported 3.20.
- The ESXi module's header takes the password from `TF_VAR_esxi_password`, never a command line.
- Examples, fixtures and tests use neutral words (`DEMO_SECRET`, `web-portal`, `admin`).
- **`packaging/install.sh` and the GitHub Action check the archive against the release's
  `SHA256SUMS`**, the Action on Windows too (it checked nothing there); the archives hold an
  `isoloom-<target>/` folder. CI runs on every push to `main` and every pull request, with
  SemVer checked against crates.io, the MSRV checked with Rust 1.88 itself, and the links between
  the docs checked. Contributions no longer ask for a DCO sign-off, which nothing checked.

- **A machine's size follows one rule everywhere**: its `resources`, each field left out the
  default of the form it runs as (a container 1 CPU, 512 MB, 5 GB; a VM 1 CPU, 1024 MB, 20 GB).
  Every lab machine of a run manifest carries `machines[].resources` as it runs on that target
  (Compose set it only when the spec did, Vagrant always with the VM defaults, Terraform never),
  and `resolved.json` gives a machine's size in each of its forms, `resources.docker` and
  `resources.vm` (it gave every machine the VM defaults): **`resolved_version` is 4** (5 since a
  lab machine's role is `member`). The spec's
  docs say so.
- **An input read as a file is the input's own slot on every target**: on `cloud-vm` it was a
  secret slot named `input-<name>`; it is the slot `<INPUT>` of kind `input`, delivered over SSH to
  the machines reading it as a file (and an entry of the module's `inputs` for those reading it in
  their environment). A VM keeps its value under the input's name
  (`/var/lib/isoloom/secrets/<INPUT>`, was `input-<name>`). A `cloud-vm` secret slot names its
  store and is required, as on `docker` and `vagrant`.
- **Every Kubernetes object carries `app.kubernetes.io/managed-by: isoloom`**, as Compose's
  containers carry `isoloom.managed` and the clouds' resources `managed-by`. Google Cloud's project
  of its own and Linode's firewalls carry the environment's labels and tags.
- **The controller is `isoloom-controller` in Proxmox's run manifests and in the `checks` output
  of Proxmox, ESXi and the clouds** (was `controller`).
- **`docker-vm`'s `up` provisions `nat-route` first** (`--provision-with nat-route,...`),
  and every Linux VM of the Vagrant target has that provisioner first: see Fixed.
- The run manifest's `entry` output role is "the address a user opens first", and a dormant port
  "one nothing listens on until something in the machine starts it" (schemas regenerated).
- CI's `check` job runs the quality ratchet, as the release gate does; its `terraform` job
  validates the ESXi modules and the cloud-services module too. `publish-crates.yml` pins
  `actions/checkout` and `rust-lang/crates-io-auth-action` to commit SHAs.
- **`isoloom check` checks what `isoloom generate` writes**: a profile's pinned target, or the one
  `--target` names (new), else every target. A target asked for that refuses the lab fails.
- **A cloud refuses a machine bigger than its largest size**, naming the machine, the memory it
  asks for and that size (DigitalOcean 8 GB; AWS, Google Cloud and Linode 16 GB; AWS and Google
  Cloud 32 GB for a machine that nests; Azure 128 GB). It used to get the largest size silently.
- **The controller's disk is the spec's `controller.resources.disk_gb`, else 10 GB, on every
  target** (AWS ignored the spec's; Proxmox gave 8 GB, AWS and Google Cloud the image's). Azure
  keeps its image's 30 GB floor. ESXi's controller installs the SSH client, as the others do.
- **`terraform init` may take 900 s on every target** (Proxmox's run manifests gave it 600 s).
- **`cargo xtask catalogue check` requires `--runner`**: there is no default runner.
- **Machine names and aliases starting with `isoloom-` are refused.** They are Isoloom's own (its
  controller, the containers' VM, the check stand-in and runners, the route sidecars, the init
  jobs): a machine named `isoloom-access` collided with the stand-in, and `isoloom-web` shared
  `web`'s check step. `docs/spec.md` says so.
- **Compose's start removes the services the lab no longer has** (`up --remove-orphans`), on this
  computer and in a VM: a machine taken out of a lab, then the run brought up to date, goes.
  Services behind a profile that isn't started are still the file's, so they stay.
- **A `cloud-vm` machine sets itself up once, from its first boot's user data.** Its instance
  ignores later changes to its user data (`lifecycle { ignore_changes }`): a later apply without
  the launch's values, which a run never keeps, no longer stops and restarts it to change them
  (AWS) or replaces it with a new VM (Azure's `custom_data`, GCP's `metadata_startup_script`,
  DigitalOcean's `user_data`, Oracle Cloud's `metadata["user_data"]`, Linode's
  `metadata[0].user_data`, which its provider replaces an instance for too). The controller
  (Ansible) does the same, AWS's included.
- **`cloud-vm` refuses a machine whose user data is over its cloud's cap**, naming the machine
  (the controller included), instead of letting the apply fail: AWS's 16 KB counted after gzip,
  Azure's 65535 bytes of custom data, Google Cloud's 256 KB startup script, DigitalOcean's 64 KB,
  Linode's 65535 bytes, and Oracle Cloud's 32000 bytes of metadata (the user data's base64 and
  1 KB for the SSH key). The other clouds keep their modules (`isoloom targets` says which).
  What is measured is the text Isoloom writes; the values Terraform fills in at apply are left
  out.
- **A `cloud-docker` host keeps its first boot's expiry** the same way: a later apply with another
  `expires_at` no longer stops and starts the AWS host or replaces the Azure, DigitalOcean, Linode
  or Oracle Cloud one. GCP's startup script is a `metadata` entry, which the provider updates in
  place, and the next boot schedules the new expiry.
- **Generated files and messages name no particular runner.** Usage comments, the check
  runners' headers, a set-up's waits for its secrets and its project, and the `ssh_public_key`
  variable's description say "the runner (run.json)"; a refusal no longer names the removed
  `isoloom run`.
- **A `cloud-vm` Linux machine is named after itself**, as on every other target, not after its
  address or its image (Kali's names itself `kali`); kept through a reboot.
- **A refusal for an OS AWS has no image of lists the ones it has from its image table**, Kali
  among them (it was left out); every cloud's list, and whether it has an image at all, is read
  from its own image table, so they can't drift (`Windows Server 2016/2019/2022/2025`; Oracle
  Cloud's `Debian 12/13 on Ubuntu 24.04` from the Ubuntu each OS runs on there).
- **A containers' host VM has at least 40 GB of disk** (`HostSize::MIN_DISK_GB`) on every cloud
  and on QEMU: room for a large image pulled on it (a full tools image unpacks to about 12 GB,
  and an access machine's may be one the runner is given) beside the lab's own. GCP had 30 GB fixed, Azure the image's default,
  and docker-vm on QEMU its own 40 GB whatever the containers needed; the size follows the
  containers beyond that, from the spec's defaults.
  `docker-vm` on Proxmox now follows it too (its VM's disk was 30 GB whatever the containers
  asked), and every containers' host has at least 2 GB of memory (`HostSize::MIN_MEMORY_MB`), as
  only `docker-vm`'s Vagrant VM had: a small lab's host on Proxmox and the clouds' run manifests
  had 1.5 GB.
- The run manifests' and the spec's docs no longer name a particular program running them.
- **The process Isoloom gives a container that runs services is its "supervisor"**, not its
  "runner", which is what runs a run manifest: the generated script's header ("run by Isoloom's
  supervisor"), the shell library's message for a service left to it, and the docs say so. The
  script's paths (`.isoloom/configure/<machine>/run`, `/usr/local/bin/isoloom-run`) are unchanged.
  In the library, `ContainerProcess::is_runner` is `is_supervisor` (the configure module is
  crate-internal, below).
- The tier list's evidence notes (`isoloom targets --json`, `isoloom matrix --json`) name no
  particular runner or build of one: "re-validated end to end through a runner".
- **Every Terraform module describes `ssh_public_key` from one definition** ("The SSH public key
  the machines let in: whoever holds its private key signs in, ..."), which ends with who does:
  the runner (run.json), to deliver the project and run the checks, on the clouds and Proxmox;
  Terraform itself, to set the machines up, on ESXi. The Proxmox and ESXi modules each had their
  own ("Installed for the user `isoloom`..."). It stays required on the clouds and ESXi and empty
  by default on Proxmox.
- **`esxi` refuses a secret's or an input's value as a file** (`files: [{ path, secret }]`,
  `files: [{ path, input }]`): its machine waited for a runner to deliver the value, and nothing
  delivers one to an ESXi machine, reached only through the router, so the apply failed after half
  an hour. The capability matrix says ✗ for `files[].secret`, `files[].input` and `files[].uid`
  on `esxi`.
- **The files of a target without a run manifest point at the by-hand way, not the runner.**
  Kubernetes' checks Job and Helm chart say how to pipe an `exec` check into its machine (`kubectl
  exec -i deploy/<machine> -- sh -s`) and its Secret's usage how to create it. A check runner's
  header says what it prints ("each prints a PASS or FAIL line"), not who runs it.
- **The `openssh` catalogue entry's login account defaults to `user`** (was `ctf`). A lab that
  relied on the default and signs in as `ctf` sets `with: { username: ctf }`.
- **Generated text, schemas and the tier list name no particular kind of lab or host.** The run
  manifest's name hints are `my-lab` and `APP_TOKEN`, a runner-set param is "an operator's IP",
  an input "an access token, a password"; Vagrant's `ISOLOOM_SSH_PROXY_COMMAND` describes the
  param itself; the spec's examples, messages and the matrix say token where they said flag. The
  tier list's hosts are `linux-1`, `linux-2`, `macos-arm64` and `windows-11`, and its notes
  (`isoloom targets --json`, `isoloom matrix`) name no private lab or app.
- **A cloud's `cloud-docker` and `cloud-vm` modules share one source** (its usage, variables,
  provider, images and their users), so they no longer drift:
  - AWS's `cloud-docker` tags every resource as `cloud-vm` does (`isoloom-environment`,
    `isoloom-instance`; was `isoloom:environment` without the instance).
  - `cloud-docker`'s usage says what its cloud needs (`-var billing_account` on Google Cloud,
    `-var compartment_id` on Oracle Cloud, the `# Auth:` line on DigitalOcean, Linode and Oracle
    Cloud), its Oracle Cloud variables have their descriptions, and DigitalOcean and Linode have
    their `provider` block.
  - The Docker host's image is its cloud's image of Debian 12 from the image table (Ubuntu 24.04
    on Oracle Cloud), AWS's limited to x86-64; on Google Cloud its user is the image's, `admin`
    (was `isoloom`), as on `cloud-vm`.
  - Azure's Docker host takes `cloud-vm`'s OS disk and image, and every one of its resources the
    tags.
- **AWS `cloud-vm` instances are hardened as the `cloud-docker` host is**: an encrypted gp3 root
  disk, instance metadata by session token only (IMDSv2), and terminated when they shut
  themselves down (the run's expiry), not left stopped. A machine's own AMI
  (`overrides.aws.machines.<machine>.image`) must support IMDSv2.
- **DigitalOcean's `cloud-docker` firewall lets ICMP out**, as `cloud-vm`'s does: ping and path
  MTU discovery from the containers (every other cloud lets everything out).
- **One rule for what several crates wrote each their own way** (library): a check runner's name
  (`isoloom_render::container::check_runner`, `CHECK_RUNNER_PREFIX`), Isoloom's folder on a Linux
  VM (`isoloom_spec::linux::STATE_DIR`, every path under it derived from it) and on a Windows
  one (`isoloom_spec::windows::ISOLOOM_DIR`, `READY_FILE` derived from it), the containers' VM in a run manifest
  (`run_manifest::guest::GuestCompose::docker_host`, `docker_host_outputs`), Proxmox's server
  variables, a name's DNS-label rule (`isoloom_spec::validate::dns_label`, which the catalogue
  shares), and a step file's kind by its extension (`isoloom_spec::syntax::has_extension`;
  `isoloom_plan::lifecycle::has_extension` is gone). The `docker-vm` Proxmox module's variables read as the `proxmox` module's.
- **Every Terraform module and its run manifest name Terraform 1.6.0 as the oldest** (one rule,
  `required_version = ">= 1.6.0"`): the cloud modules' run manifests said 1.11.0, for
  write-only attributes the modules never used, and Terraform 1.6.6 validates every cloud and
  server module. Proxmox on macOS runs Terraform from `hashicorp/terraform:1.16.7`, pinned by
  digest (was 1.9.8).

### Fixed

- **`docker-vm` runs on an Apple Silicon Mac with VirtualBox, VMware Fusion and Parallels**:
  its VM booted `generic/debian12` on every provider but UTM and QEMU, whatever the computer's
  architecture, and that box has x86-64 builds only for those three, so VirtualBox refused to
  start it ("platform architecture x86 is not supported on ARM") and the others would have too.
  It now boots Debian 12's boxes as a `debian@12` machine of the `vagrant` target does, each
  provider's build for the computer's architecture: `bento/debian-12` on VirtualBox, VMware,
  Parallels and ESXi, `generic/debian12` on libvirt, `cloud-image/debian-12` on QEMU and
  `utm/bookworm` on UTM, each with an amd64 and an arm64 build. A test holds every provider the
  VM is offered on, on either architecture, to a box with that build.
- **`proxmox`: a router that reported no address yet fails with its own message**: the uplink
  postcondition read `flatten(self.ipv4_addresses)`, which Terraform refuses on `null` (no guest
  agent answer yet), so the apply failed with "Invalid function argument" instead of saying the
  router got no IPv4 address on its uplink bridge.
- **A Linux VM keeps its addresses where NetworkManager runs** (Kali, Fedora, desktop Ubuntu):
  NetworkManager took each environment card Vagrant had given a static address, asked DHCP (the
  networks have none) and dropped the address when that timed out, so nothing on the network
  reached the VM. A new `addresses` provisioner, at every `vagrant up`, leaves those cards to
  Vagrant (now and at NetworkManager's later starts) and puts back an address already dropped.
- **`docker-vm` on libvirt takes a machine with host folders added while it runs**: the host VM's
  memory is shared from the start (memfd), which virtiofs needs and libvirt can't add to a running
  VM; adding one used to fail its reload with "'virtiofs' requires shared memory".
- **A Terraform set-up and the controller read the ready file as the runner does**: a stopped
  set-up is a first line starting `failed: ` (the `isoloom-ready/1` grammar's prefix, now
  `isoloom_manifest::ReadyLine::FAILED_PREFIX`, beside `READY` and `RUNNING_PREFIX`), not any
  line starting `failed:`; the shell's `case` patterns and the lines the set-up writes come from
  the same constants.
- **A machine whose configuration doesn't resolve fails the generation** (a bug of lowering,
  which refuses such steps first), instead of a release build planning its VM with no
  configuration at all.
- **A `rate_limit` that isn't a rate fails the generation** of a lab the library generates
  without validating it, instead of Proxmox's devices getting no rate limit.
- **Proxmox's `slot` is checked**: the `proxmox` module and `docker-vm`'s Proxmox module refuse a
  slot outside 1 to 99 at plan time, as ESXi's does outside 1 to 63, instead of making SDN ids
  and MACs the server refused at apply time.
- **`external`'s `requirements.yml` installs**: it names a collection by its archive's URL with
  `type: url`, the form `ansible-galaxy collection install -r` takes (a `source:` was read as a
  Galaxy server, and the install failed). Galaxy checks no hash of such an archive, so the file
  gives the catalogue's pinned SHA-256 in a comment, and the external guide says how to check the
  archive before installing it.
- **`resolved.json` and `isoloom targets` give one reason a target isn't possible**: a spec with
  `cloud:` says cloud services run on `cloud-services` only, one without says `cloud-services`
  needs `cloud:`, and "left out by `targets:`" only when the spec has `targets:`.
- **ESXi's run manifest names no set-up log**: on ESXi Terraform sets the machines up over SSH,
  and the ready files named cloud-init's log, which holds only the router's.
- **`import compose` notes a GPU device after the first** (a machine has one GPU request) and a
  `count` that is neither a number nor `all`, instead of keeping the last device and every GPU.
- **`isoloom profiles` warns about a file it skips** (a name that isn't kebab-case), and a profiles
  folder it can't read is an error, not no profile; an `ISOLOOM_PROFILE` that isn't text is an
  error instead of running without the profile.
- **The Docker host's `setup.sh` says it is piped into `sh -s` as root**, as on Linode's root
  login, and the docs give the order the runner follows: the project, then Docker.
- **The external docs say Windows hosts are reached over SSH** (OpenSSH on Windows, PowerShell), as
  the inventory reaches them, not over WinRM.
- **A Windows VM's administrator is put in the Administrators group by its SID on AWS too**, which
  works on a Windows image of any language, and only once the user is there; AWS's WinRM set-up is
  the servers' (one `isoloom winrm` firewall rule, each rule made once).
- **Vagrant unpacks the project as every target does**: as root, the old copy removed first, the
  files root's, the archive removed after.
- **The run manifest's `Cidr` is a block**: an address with bits past the prefix (`10.30.0.1/24`)
  is refused, and the schema's pattern refuses a prefix past the address's width (`/999`).
- **"environment", not "lab", in the generated files left**: Hyper-V's Linux VMs set their
  addresses with `/etc/isoloom/env-net.sh` (`isoloom-env-net.service`), and a Cisco appliance's
  IOS domain is the environment's private DNS domain, `<name>.internal` unless `dns.private` sets
  one. On Google Cloud, the firewall rule that lets a sealed machine reach the environment's own
  blocks is `<machine>_environment_<network>` (named `<env>-<machine>-environment-<network>`), not
  `<machine>_lab_<network>`: a module applied with the old name replaces that rule on its next
  apply.
- **What the code says states facts, not a roadmap**: no "(yet)" in the `cloud:` validation
  message or a Compose draft's header; a test holds every string literal of the sources to it.
  ESXi's `images` variable gives its default OVAs' SHA-256, which its provider checks none of.
- **A Proxmox lab whose server lost one of its resources can be destroyed.** The `down` runs
  `terraform destroy` without a refresh (a refresh waits on a router whose guest agent never ran),
  so a resource the server no longer has (a host reset after an apply cut short) reaches
  bpg/proxmox's delete, and the IP set's, the VM's and the container's fail on it rather than
  counting it done: an IP set a reset host lost failed every destroy of the lab with `no such
  IPSet 'iso1n0'`. The `proxmox` and Proxmox `docker-vm` run manifests now name those errors
  (`identity.terraform.gone`, above), and a runner that reads them drops such a resource from the
  state and destroys again. The other resources' deletes already count one that is gone done.
- **`cloud-docker` on Linode runs its steps without `sudo`**: its host signs in as root and its
  Debian has none, so every SSH step and Compose command failed with `sudo: not found`.
- **`isoloom profiles` checks the environment `generate --profile` writes**, the defaults' tags
  included: a tag clash it passed stopped `generate`.
- **On Hyper-V, a VM's published port answers on the host port the run reports.** Hyper-V
  ignores `forwarded_port`, so the Vagrantfile relays each published TCP port itself (Windows'
  port proxy), but the relay listened on the spec's `publish` number while the forward, and the
  run, took the host port the runner chose (`ISOLOOM_HOSTPORTS`): the run's URL didn't answer.
  The relay, and its removal with the VM, now take the forward's own host number, written once
  for both, the `publish` number still the fallback when the runner chose none.
- **A profile's name follows a spec's name rule.** `-p a--b` and a name longer than 63
  characters were taken; they are refused as not kebab-case, and `isoloom profiles` leaves such
  files out.
- **A template `isoloom validate` can't read says why.** Any failure to read it (a folder at
  its path, no permission) was reported as "isn't a text file"; that is said now only of a file
  that isn't UTF-8 text, and any other failure gives the error.
- **`isoloom validate`'s warning about an access machine with no form names both targets that
  take it.** It said every target but `external` refuses the machine; `cloud-services` takes it
  too.
- **`CheckLine::parse` drops the spaces after a FAIL line's name, as after a PASS line's.**
  `isoloom-check: FAIL web  ` read the name `web  `.
- **Generating every target fails when two targets write one path with other contents.**
  `generate_all` (and so `isoloom generate` and `check` without `--target`) kept the first
  target's file and dropped the later one without a word; it now leaves that target out with an
  internal error, which fails the command. A file two targets write the same (the `docker`
  target's Compose file, which `docker-vm` runs) is still written once.
- **Every command that reads the environment reads it as `generate` does.** `targets`,
  `validate`, `resources` and `profiles` took neither `--images` nor `-s`, and `graph`, `report`,
  `message` and `inspect` took `-s` but not `--images`: with an image table, `isoloom targets`
  and the snapshot's `targets` said ✗ for a target `generate --images` writes. Each now takes
  both, and `report` reads the Vagrant provider from the defaults it was given.
- **hybrid's containers' host starts a set-up job nothing waits for after the rest is up.** A
  container with `setup:` no other machine depends on has a one-shot job, and the host's
  `docker compose up --wait` failed when it exited, so `vagrant up` failed. The host now waits for
  everything else, then runs each such job attached, as the `docker` and `docker-vm` run manifests
  do. The `# Start:` line atop the generated `compose.yml` does the same (and builds), so the
  hand-run start works for such a spec.
- **`isoloom import` carries over what the format has, instead of saying it can't.** A Compose
  volume shared between services becomes a top-level `volumes:` entry held by the first machine
  that mounts it, and a service's network `aliases` its machine's `aliases` (said when the
  service had them on some of its networks only); a Vagrant `public_network` becomes a `bridged`
  network (by DHCP, with a placeholder block to set, when it has no `ip`), and a
  `synced_folder` a `host_folders` entry. A `synced_folder`'s options after its paths
  (`disabled: true` among them) were not read either.
- **A tmpfs `mode` that isn't three or four octal digits stops the spec where it is written.**
  Validation said so, but Compose dropped such a mode silently when it rendered; the mode is read
  once now, as a file's is.
- **docker-vm's Vagrant VM doesn't fail its set-up on an sshd not reloaded yet.** Its
  `accept-env` step reloaded sshd with no fallback, unlike the Terraform-made Docker hosts; one
  rule now writes the drop-in and reloads sshd for every VM the launch's values reach over SSH.
- **hybrid's containers' host is set up as docker-vm's VM is.** One builder writes both, under the
  same provisioner names (`project`, `ca-certificates`, `docker`), and the hybrid host gains the
  rule letting published ports reach containers whose networks have no default route.
- **`isoloom report ports` on Hyper-V says only what isn't there.** Its note said no port is
  forwarded on Hyper-V; the Vagrantfile relays each published TCP port on the host port the run
  reports, so the note names the UDP ones alone.
- **ESXi seals its `internet: false` networks, as Proxmox does.** Its router wrote a sealed
  ruleset that nothing applied (ESXi had no run manifest, so no seal step), and every network kept
  the internet while the capability matrix said ✓. ESXi's run manifest now seals them once the
  machines are set up, with Proxmox's own step (`lifecycle.seal`: one `ssh.run` on the router,
  `isoloom_sealed`), from the same code; the module's router comment and the
  [ESXi guide](docs/guide/targets/esxi.md) say so, and tests hold the matrix's ✓, the guides and
  the run manifests to each other.
- **Proxmox's seal is one SSH step.** Its `terraform apply` with `isoloom_sealed` changed
  nothing (the module has no such variable) and is gone; the router is sealed by the SSH step,
  which also keeps the sealed ruleset for later boots.
- **`isoloom generate` never writes through a symbolic link.** A clone holding
  `.isoloom/docker/run.json` (or `.isoloom/docker`) as a link elsewhere had the generated file
  written where the link led, outside the project. A generated file whose path goes through a
  link, or is one, now stops `generate` and `check` before anything is written, and each file is
  written beside its place and renamed into it.
- **`docker-vm` and hybrid's containers' host never run a value given at launch.** Their
  Vagrantfiles handed the inputs to the `environment`, `checks` and `containers` provisioners as
  they were, and Vagrant writes a provisioner's environment into a double-quoted shell string: a
  `$(...)` or a backquote in a value ran in the VM, as root. The values now travel in base64, as
  the other VMs' always did, and each script decodes them first.
- **A cloud machine's set-up script is readable by root alone.** `cloud-vm`'s user data wrote
  `/var/lib/isoloom/setup.sh` under the default umask, readable by every account on the machine,
  and it holds the sensitive inputs in base64 (and, on the controller, its private key and the
  inventory with the Windows password). It is now a fresh file written under umask 077.
- **No copy of the project takes the tools' state, nor outputs its machine doesn't read.**
  `docker-vm`'s project step, the runner's `project.archive` (`cloud-docker`, `docker-vm` on
  Proxmox, `cloud-vm`) and ESXi's archive copied every one of Isoloom's outputs into the machines,
  other targets' folders included, with what the tools write there: a Terraform state (the secrets
  Terraform saw) and a cloud machine's login (`.isoloom-reach/`); ESXi's also took a state of the
  project's own. Every copy now follows one rule, `isoloom_manifest::ignore::copy_rules`, read
  after the project's `.isoloomignore` so it can't bring any of it back: Isoloom's outputs out but
  those the machine reads (a Compose VM, the `docker` target's folder and `.isoloom/configure/`;
  hybrid's host, its Compose file), version control, Terraform's cache, state, lock and crash
  logs, Vagrant's machine folders and the runner's logins out at any depth. The Vagrant project
  step takes `rules:` (the lines to follow) in place of `generated:` and `extra:`.
- **Ansible: a machine named with a `-` works.** Its role's variables were
  `isoloom_machine_web-front_file`, which Jinja reads as a subtraction, so every task naming a
  project file failed. A role's name, and the variables it registers, now take `_` for `-`
  (`isoloom_machine_web_front`).
- **A message naming a cloud output reaches the run manifest.** `{{ cloud.outputs.<name> }}`
  validated, but the run manifest's `message` was `null` and `isoloom message` failed (the
  `cloud-bucket` example). The message is read by the spec's one placeholder grammar
  (`isoloom_spec::syntax::placeholder::read`): a cloud output is `${outputs.<name>}` in the run
  manifest, and stays as written in `isoloom message` and `resolved.json`, since only the runner
  knows it. Library: `isoloom_targets::Error::Placeholder` says `why` (was `hint`), `fill` takes
  the message's paths only, `isoloom_spec::placeholders` (the `{{ }}` scanner) is public, and
  `isoloom_spec::syntax::placeholder::Part` is exhaustive.
- **`cloud-docker` sizes a DigitalOcean or Linode host for its disk, and leaves out a cloud too
  small.** Their host was chosen by the containers' memory alone, though a droplet's or a plan's
  disk comes with its size: 200 GB of containers got an 80 GB droplet. Those two now take the
  smallest of their sizes (`cloud-vm`'s table, which gains DigitalOcean's `s-8vcpu-16gb`) with the
  CPUs, memory and disk the containers count, and a cloud whose largest host lacks the memory or
  disk is refused on its own, its module and run manifest left out (`resolved.json`'s
  `targets.clouds` lists `cloud-docker`'s clouds too, and `isoloom_targets::cloud_refusals`
  answers for it); the target is refused when every cloud is, naming each cloud's reason.
- **Ansible keeps a value that reads like a number, a boolean or a date a string.** Only an
  all-digit value was quoted, so `1.10`, `0x10`, `1_000`, `y` or `2024-01-02` reached a module as
  a number, a boolean or a date. A value is plain now only when it starts with a letter, `_` or
  `/` and isn't one of YAML 1.1's booleans or null in any case; any other is quoted.
- **`isoloom import vagrant` says why a Vagrantfile failed.** A Vagrantfile that failed under
  Vagrant's own Ruby was run again under the next one, whose error replaced it; a Ruby that
  couldn't start for another reason than not being installed was passed over silently; and a
  `puts` in the Vagrantfile broke the recording. The first Ruby that starts decides now, one that
  can't start is the error, and what the Vagrantfile prints goes to stderr.
- **`generate` and `check` say no when no target is left.** When every target refused the lab,
  `generate` removed every file it had written before and exited 0, and `check` then passed with
  nothing to compare. A generation with no file is now a no (exit 1) that writes and removes
  nothing, and `check` is a no too.
- **A VM's ready file names each step of its set-up.** Trusting the certificate authorities,
  copying the project, forwarding and restarting all read `running: set-up`; each says what it is
  now (`running: certificate authorities`, as the controller's does).
- **`seal: best-effort` on a machine with `count:` warns once, at its line.** Each copy had a
  warning of its own, at a path the spec doesn't have.
- **The quality ratchet fails without its baseline.** With the baseline deleted, `cargo xtask
  quality` wrote a new one from today's counts and passed, so any count could go up; a source
  folder it couldn't read counted as empty. A missing baseline now fails (`--init` writes the
  first one), and a folder that can't be read is the error.
- **What Isoloom says calls the environment an environment.** A run manifest's notes (`Starting
  the lab's containers…`), refusals and messages said "lab" where the spec, the README and the
  manifest say environment; they say environment now. `ARCHITECTURE.md` defines the terms: the
  library's `Lab` is an `isoloom.yml` project ready to generate, from which each target's
  environment is planned.
- **A template filled in for two places generates.** Two `template:` steps of one machine
  reading the same file stopped `generate` (`wrote … rendered/conf/site.conf twice`); the filled
  file is written once per source.
- **Every command reads the defaults' tags as `generate` does, by the spec's rules.**
  `validate`, `targets` and `resources` read the spec without the defaults, so a tag the defaults
  add (`ISOLOOM_TAGS__TEAM=dev` beside the spec's `Team`) passed `validate` and then failed
  `generate`, blamed on the spec's line. Every command now builds the lab with the defaults
  applied, and a tag of the defaults no cloud takes, or clashing with the spec's, is refused where
  the defaults are loaded, naming the layer that set it (`defaults (environment
  ISOLOOM_TAGS__TEAM): tag `team`: …`). Library: `isoloom_spec::Error::DefaultTag`;
  `Resolved::tags_under` (was `Defaults::tags_under`) returns a `Result`.
- **A tag's rules are the strictest cloud's, as documented.** A value was allowed 255 bytes, but
  Linode takes a `key:value` tag of 3 to 50 characters (`x:` was too short, a long one too long),
  and the length was counted in bytes against a message saying characters. A tag is now refused
  unless `key:value` is 3 to 50 characters, its value on one line; the spec's tags and the
  defaults' follow the same rules.
- **A project path with a space works on every target.** A spec takes `provision/my setup.sh`,
  but the Dockerfiles wrote `COPY provision/my setup.sh provision/my setup.sh` and the set-up and
  check commands `sh provision/my setup.sh`, two words. Every `COPY` is now in its JSON form
  (`COPY ["provision/my setup.sh", …]`), and every shell command quotes the project path it runs
  (a VM's set-up and playbook, a check script on every target, the Vagrant check refresh, the
  controller's playbooks, their requirements and inventories).
- **The message's `.published` and `.url` name a published port**: validation took them on a
  port without `publish:`, which `isoloom message` then refused, and its fix suggested one; a
  fix is now a placeholder that resolves (a published port's `.published`, else a port's `.port`,
  else an address).
- **The Ansible project fails when a firewall step's collection has no pin** (library:
  `isoloom_ansible::Error::Collection`) instead of leaving `requirements.yml` out silently.
- **A check or `provision:` file is a playbook by its extension in any case**, as a step's file
  is (`checks/site.YML` ran as a shell script): one rule, `isoloom_spec::syntax::is_yaml_file`.
- **A tag from the environment or a `-s` is its text as written**: `ISOLOOM_TAGS__ACCOUNT=0x1F`
  was read as YAML, the tag `31` (`1e3` was `1000`).
- **Docker: a network appliance joins the existing networks it is on** (`overrides.docker.networks.<n>.external`),
  at its fixed address and after its own interfaces (the next `ethN`); its interfaces replaced
  every network, so it was left off them silently.
- **Kubernetes: a project script's `ConfigMap` key is valid and its own.** A key was the path
  with `/` as `__`: a space (`setup: [build/cache/my seed.sh]`) gave an invalid key and an
  unquoted `sh` command, and `a/b__c` and `a__b/c` shared one. Any byte but a letter, digit, `-`
  or `.` is now `_` and its two hex digits (`/` stays `__`), a leading `.` too (a key can't start
  with `..`), so every path has its own key, a single word; one past Kubernetes' 253 characters
  keeps its start and ends with the path's hash.
- **`isoloom generate` refuses a bad `.isoloom/.generated` before it writes anything**: it wrote
  every file, then refused the list (a path outside `.isoloom/`, one reached through a link),
  leaving a half-done generation.
- **`isoloom check` checks `.isoloom/.generated`** like any generated file: a list deleted or
  edited passed, and `generate` then removed nothing it should. Files a 1.x `generate` wrote are
  in no list, so they are never removed: regenerate once from scratch
  ([migrating to 2.0](docs/guide/migrating-to-2.0.md)).
- **The Ansible renderer's multi-line strings read back as written.** A block scalar had no
  indentation indicator and its lines were trimmed: a command or file whose first line starts
  with spaces made YAML that doesn't parse, and trailing spaces and extra final newlines were lost (the
  shell renderer kept them). A block scalar now carries its indentation (`|2`) and keeps every
  final newline (`|2+`); text a block can't hold exactly (a line ending in a space, a control
  character) is double-quoted with escapes.
- **Security: the controller's inventory is owner-only.** On the clouds, Proxmox and ESXi the
  controller wrote `/etc/isoloom/inventory.ini`, which holds the Windows machines' generated
  password, world-readable (`0644`); it is `0600` like the controller's key, and only root (the
  playbooks, the checks) reads it.
- **Security: a box name never runs as Ruby.** The access machine's box was written into the
  Vagrantfile with Rust's debug quoting, which leaves Ruby's `#{…}` live: an image table giving
  `vagrant: 'corp/deb#{`id`}'` ran `id` on the host whenever Vagrant read the file. It is a
  Ruby string literal like every other now, and a box name (`vagrant`, `qemu`, `hyperv` in the
  image table or `vm.image`, `box` and `boxes` under `overrides.vagrant`) must be letters,
  digits, `.`, `_` and `-` after an optional `<org>/`; anything else is refused (`invalid-value`
  in a spec, an error reading the image table).
- **Security: Ansible never evaluates Jinja in the spec's text.** The Ansible renderer passed a
  step's command, path, name, unit or file contents to Ansible as plain strings, which Ansible
  templates: a `{{ lookup('pipe', …) }}` in a `command:` ran on the machine running the play
  instead of reaching the host as text. Every such string holding `{{`, `{%` or `{#` is now
  written `!unsafe`, and a project file (`copy`, `run`, `playbook`) is named through a task
  variable (`isoloom_machine_<m>_file`) beside the play's `isoloom_project`, so the shell renderer
  and the Ansible one install the same literal text.
- **A service whose recipe the machine's OS can't carry is a problem of the spec** (`conflict`
  at `machines.<m>.service`), as an app's own steps are a target's refusal: the plan dropped
  such a configuration and set the machine up without it. No entry of the built-in catalogue
  offers such an OS today; one that did would have been left unconfigured, silently.
- **`docker-vm`'s Vagrantfile runs the run manifest's commands, with their failure policy.** Its
  `environment` provisioner chained the start steps with `&&`, so a tolerated one (the pull of
  the lab's published images) stopped the start when it failed; each step now ends the script
  on failure unless the manifest tolerates it. Its `checks` provisioner runs the manifest's own
  stand-in set-up, runners and tear-down (one runner per position, in the Compose project the
  start made) instead of rebuilding them, and the Vagrant run manifest refuses to omit a VM's
  boot digest (`NoBootDigest`, a bug) instead of writing none. Library:
  `isoloom_render::run_manifest::guest::GuestCommand::in_vm_shell`,
  `isoloom_manifest::Placeholder::root`.
- **A Proxmox LXC container is a container's size** (1 CPU, 512 MB, 5 GB unless its `resources`
  say), as its run manifest said; `main.tf` gave it a VM's (1024 MB, 20 GB). Every backend sizes a
  lab machine by one rule now (library: `isoloom_plan::MachinePlan::size`, its `resources` the
  spec's; `isoloom_plan::Size` and `Size::effective` are removed).
- **`constraints.ca_certificates` reaches Isoloom's own VMs**: the containers' Docker host
  (`docker-vm` on Vagrant and Proxmox, `cloud-docker`, the hybrid host), the controller (Vagrant,
  Proxmox, the clouds, ESXi), the router and the `shell` tool's VM trust the site's authorities
  from the project before they install Docker, Ansible or packages; behind a TLS-inspecting proxy
  their downloads failed. The Docker host gets the project first now: `docker-vm`'s and
  `cloud-docker`'s run manifests copy it before the `docker` step (`archive`, `project`,
  `docker`), and the `docker-vm` Vagrantfile provisions `project` (then `ca-certificates`)
  before `docker`.
- **A Kubernetes pod keeps `SYS_CHROOT`**, the one capability of the runtime's default set
  besides `NET_RAW` it dropped, though `baseline` allows it: sshd's privilege separation needs it.
- **A network appliance keeps the spec's `volumes`, `host_folders` and `environment`** on the
  Docker targets: its own mounts and variables (configuration files, `IOL_PID`) replaced them,
  silently. They are added to the spec's now.
- **A Proxmox router waits for its uplink address, as its check says.** The provider's wait for an
  address ended at the first IPv4 address the guest agent reported, whichever card had it: the
  router's environment addresses, set statically, came first, so on an uplink whose DHCP was slow
  or absent the check failed after about a minute instead of waiting up to 8. The router now
  starts its agent once its uplink has an IPv4 address (or after 7 minutes), and the failure says
  that an IPv6 address alone isn't enough.

- **A default region reached `main.tf` but not the run**: `isoloom generate` rewrote a cloud
  module's text for the region in the person's defaults while `run.json`'s `region` param kept the
  built-in one, which a runner hands Terraform. The lab now writes the region into the module's
  variable and the param alike.
- **Proxmox refuses secrets and inputs as files**: its machine waited half an hour for a delivery
  the run manifest had no slot for, then failed. A Proxmox machine sits behind its router, which
  guest delivery doesn't go through, so nothing could deliver them (as on ESXi). An input in a
  machine's environment still reaches it.
- **Proxmox and ESXi run checks from a Linux VM or the controller**: a position's checks ran on
  its machine whatever its OS (mixed-office's piped `sh -s` into a Windows Server), and the
  networks' from the first VM, Windows or not. The rule is the clouds': the machine when it is a
  Linux VM, else the controller, else the first Linux VM.
- **DigitalOcean and Linode pick a size that fits the disk too** (a 50 GB disk got a 25 GB
  droplet), and refuse a disk larger than their largest size's, naming the machine and the size.
- **`cloud-docker` refuses containers that need more memory than the largest Docker host**
  (16 GB), naming the container that asks for the most; they got that host all the same.
- **On UTM, a Linux VM's internet takes the network that reaches it**: vagrant_utm gives a VM
  UTM's shared network and the plugin's emulated one (QEMU user mode, `10.0.2.0/24`), both with a
  DHCP default route at the same metric, and Linux picked the emulated one, which was about 12
  times slower one day (an image pull of a gigabyte took over half an hour in `docker-vm`'s VM)
  and fast the next, when the shared network reached nothing. A `nat-route` provisioner, first and
  at every `up`, gives the shared card's default route metric 50 when that network reaches a
  public resolver, 200 otherwise, now and in that card's own network configuration
  (NetworkManager, systemd-networkd or ifupdown). It never changes the emulated card, which
  carries Vagrant's SSH session and the forwarded ports: applying a configuration to it renewed
  its lease and cut that session. It does nothing on the other providers or without a second
  default route.
- **A gateway forwards IPv6 when the lab routes it**, on every VM target (it forwarded IPv4 only
  outside Compose); its forwarding is a plan step every VM backend renders, and routers and
  gateways decide IPv6 by one rule.
- **`isoloom_targets::resolved::resolve_with` fails for an instance the lab can't be** (library):
  it returned the lab as written while its snapshot said `"instance": n`.
- **`isoloom-catalogue` fails to build without its catalogue folder** instead of embedding an
  empty catalogue.
- **A cloud VM keeps its set-up across every reboot**: its set-up unit stays enabled, and at
  every boot it schedules the run's expiry again and brings back what a restart undoes (extra
  interfaces, routes, the inputs file); it used to stop first once the set-up was done. A
  cloud-docker host schedules its expiry from a boot unit too (its user data runs once).
- **Published ports moved inside a cloud VM survive a reboot**: the redirects are an nftables
  ruleset loaded at every boot, nft installed with the machine's package manager (no `sudo`
  or `apt-get` in the root set-up).
- **On `docker`, a gateway machine keeps the spec's `sysctls`** beside the forwarding ones; they
  were replaced.
- **Oracle Cloud's cloud-docker host gets the disk its containers need**
  (`boot_volume_size_in_gbs`, 50 GB at least).
- **Data volumes carry the environment's tags** on Google Cloud (labels), DigitalOcean and Linode,
  so a reaper finds them.
- **`docker-vm`'s run manifest names its VM only under the providers it offers** (no `hyperv`
  entry in `native.vm_names`).
- **Chart.yaml names the real packaging command** (`helm package .isoloom/kubernetes/chart
  --version <v>`).
- **`isoloom import vagrant` says what it changed in a private network**: an address that isn't
  IPv4 was dropped silently, and a netmask wider than /24 (`255.255.0.0`) narrowed to the
  address's /24 silently; each is a note now ("isn't a /24 to /29; re-addressed to ..."), as the
  Compose and Terraform imports say.
- **`isoloom generate` and `isoloom check` report every target whose backend failed**, each with
  its cause, not only the first.
- **A lab machine named `docker` no longer stops `docker-vm`** (and with it every `isoloom
  generate`: "`docker` appears twice"). The VM the containers run in is `isoloom-docker-host`
  everywhere, under the prefix a lab's machines can't take: `docker-vm`'s run manifests (Vagrant's
  and Proxmox's) named it `docker`, `cloud-docker`'s `isoloom-docker-host` and the hybrid
  Vagrantfile `isoloom-docker`. A runner reads the new name from the manifest (`guest.machine`,
  `machines[]`); on QEMU, the VM's SSH port it chooses is `ISOLOOM_HOSTPORTS`'
  `isoloom-docker-host/ssh` (was `docker/ssh`). The Vagrant define stays `default`. In the
  library, `isoloom_render::container::DOCKER_HOST` names it.
- **`isoloom generate` and `isoloom check` fail when a backend fails**, instead of leaving its
  target out as if the target refused the lab. A failure (a run manifest value the manifest's own
  types refuse, a file a writer couldn't write: a bug) printed a `·` line under `generate` and
  nothing under `check`, which passed while that target's committed files went stale. Only a
  refusal of the lab (the target can't run it, as `isoloom targets` says) leaves a target out
  now; anything else stops both commands with the cause. The failure names the target being
  generated (`docker-vm`, `cloud-docker`), not the backend's own (`vagrant`, `docker`).
  `isoloom check` reports a file it can't read with the system's reason, not as missing. In the
  library: `isoloom_render::Error::Internal` and `isoloom_targets::GenerateError::Internal` keep
  the cause, `GenerateError::is_refusal` tells them apart, `isoloom_targets::Error::Refused` is
  `Error::Generate`, and `isoloom_render::Error::reason` is `Error::refusal` (`None` for a
  failure).
- **A VM's boot digest changes when its ESXi port groups move.** A Vagrantfile picked each VM's
  port groups by its networks' places in a list above `Vagrant.configure` (`LAB_NETWORKS`), which
  the digest didn't cover: a network inserted ahead of another moved a VM to other port groups
  with its digest unchanged, so a runner didn't reload it. Each VM names its port groups by their
  index in `ESXI_VIRTUAL_NETWORK` now (`esxi_networks([1, 2])`), in its own `config.vm.define`,
  and `LAB_NETWORKS` is gone. Boot digests change.
- **Compose in a VM tolerates a failed pull of the lab's published images**, as on this
  computer: an unreachable registry falls back to building (docker-vm, cloud-docker), instead of
  failing the start. Both describe the start once now.
- **A lab's own access machine can start after its checks ran.** The checks that run from the
  access machine's seat run from a stand-in at its addresses (`isoloom-access`, check profile),
  which nothing took down: once checked, the lab's access machine couldn't come up (Docker:
  "Address already in use"). Every container target's run manifest now takes the stand-ins down
  in `checks.teardown` (`stand-ins-down`), after the checks whatever happened: the docker target,
  and Compose in a VM (docker-vm on Vagrant and on Proxmox, cloud-docker). Taking them down is a
  clean-up: its failure is logged and fails no check (`failure: tolerate`). The docker-vm
  Vagrantfile's `checks` provisioner takes them down after its runners too.
- **An AWS machine that asks for a TPM plans again.** Its instance had two `lifecycle` blocks (the
  NitroTPM precondition and the set-up once), which Terraform refuses ("Duplicate lifecycle
  block"); they are one block now.
- **The cloud-docker run manifest lists the lab's networks**, by their Compose names in the VM, as
  docker-vm's does: it listed none, so a runner reported none.
- **The access machine keeps its role on the Terraform targets** (`access` in the run manifest,
  not `target`), and **an AWS machine's root disk is at least its image's** (Kali's snapshot is
  25 GB; AWS refuses a smaller root volume), or the spec's when it asks for more.
- **A cloud machine gets a size with its CPUs and an interface per network.** `cloud-vm` picked
  a size by memory (and, on DigitalOcean and Linode, disk) alone: `cpus: 8, memory_mb: 1024`
  got AWS's `t3.micro` (2 vCPUs) while the run manifest said 8 CPUs, and AWS never counted a
  machine's network interfaces, so a machine on three networks, or the controller on every one,
  got a type that takes two and the apply failed. Every cloud's size table now lists each size's
  vCPUs, memory, disk where it fixes it, and interfaces (AWS: and addresses per interface), and
  one rule picks the smallest that takes all of them, for a machine and for the controller; more
  than the largest has is refused, naming what is short. Oracle Cloud's shape gets an OCPU per
  two CPUs or per 8 GB, whichever is more (at most 64 OCPUs and 1024 GB). Google Cloud's sizes
  carry their real memory (`e2-small` 2 GB, `e2-medium` 4 GB) and go up to `e2-standard-8`.
- **An AWS Windows machine answers WinRM with NTLM, not Basic.** Its first boot turned on Basic
  authentication, which sends the password with every request over plain HTTP; Terraform's
  set-up and the controller's Ansible sign in with NTLM now, as on Azure, and Basic stays off.
  The service still takes unencrypted messages, which Terraform's WinRM client needs.
- **The Proxmox and ESXi routers trust the site's certificate authorities** before they install
  their packages (cloud-init's `ca_certs`, each file read from the project), as the CHANGELOG's
  entry on Isoloom's own VMs said: only Vagrant's router did.

- **QEMU's hub ports are one block per environment.** Each network had its own hashed base
  port, its VMs the ports after it, so two networks could hand one port to two hubs (`n9` and
  `n235` in a lab named `lab`: 38221 twice), and one hub couldn't start. The environment's VMs
  now take consecutive ports from one base, never the same twice; past 20 000 linked VMs QEMU
  refuses the environment.

- **`isoloom import vagrant`'s help says the Vagrantfile's code runs**: it said nothing is
  created, but Ruby runs the whole file on this computer (only `Vagrant` is a stand-in), so
  import only a Vagrantfile you trust.

- **A Vagrant VM's display name is ASCII**: `<lab> - <machine>` (was `<lab> · <machine>`) on
  VirtualBox, VMware, Parallels and UTM, and the docker-vm and hybrid hosts. Vagrant interpolates
  the name into its own messages, and `vagrant reload` failed on the `·` (`incompatible character
  encodings: UTF-8 and ASCII-8BIT`, seen on UTM) after a first `up` had passed.

- **On ESXi, Vagrant takes the boxes' x86-64 builds, from an Apple Silicon Mac too.** Vagrant
  picks a box's build for the computer it runs on, but `vmware_esxi`'s VMs run on the ESXi host:
  from an arm64 Mac it downloaded `bento/debian-12`'s arm64 build and uploaded it to an x86-64
  ESXi, where `ovftool` failed. The run manifest gives every step on `vmware_esxi` Vagrant's own
  `VAGRANT_HOST_ARCHITECTURE=amd64` (a `runner` param), so Vagrant takes each box's amd64 build,
  or the one build of a box that names no architecture (`StefanScherer/windows_2019`), as on an
  x86-64 computer. Setting `box_architecture` in the provider's block wouldn't do: Vagrant looks
  a machine's box up before it applies a provider's overrides, and an explicit `amd64` refuses a
  box that names no architecture. Running Vagrant yourself, set it too
  ([Vagrant](docs/guide/targets/vagrant.md#a-remote-esxi-host)). An `arm64` machine
  (`hardware.arch`) is refused on `vmware_esxi`, as the `esxi` target refuses it.

### Removed

- **Library: one home for each rule.** `isoloom_spec::os::{Family, FAMILIES}` are
  `os::{Distro, DISTROS}`, and an `Os` carries its `Installer` (`Os::installs_with_apt` is the
  one apt rule); `isoloom_catalogue::codename` is crate-internal, and
  `isoloom_catalogue::apt_defaults` fills in an apt repository's suite and components.
  `isoloom_plan::checks::{Render, script}` (the sh check runner) are
  `isoloom_render::checks::{Render, script}`, and `isoloom_manifest::CheckLine` writes the lines
  too (`Display`, `pass_line`, `fail_line`, `end_line`). `isoloom_spec::validate::{kebab,
  is_variable}` and `validate::Cidr::{netmask, enclosing}` are public. The catalogue's
  `conformance` module and `Fetches`, `KeyCheck` and `RepositoryFetch` are behind its
  `maintenance` feature, which only `cargo xtask` turns on.
- **Library: no backend's builder in `isoloom-render`.** `container::{start_commands, leaf_jobs,
  as_arguments}` are gone (the Compose backend's start plan is the one rule;
  `HybridContainers::start` carries the hybrid host's line). The run-manifest builders only
  Terraform used (`run_manifest::{terraform_output, outputs_at}`, `guest::{ssh_run, into_vm,
  setup_script, docker_host_outputs}`, `GuestCompose::accept_env_command`) and the one Vagrant
  used (`GuestCommand::in_vm_shell`) are those backends' own. `inventory::Access`'s presets
  (`vagrant`, `proxmox`, `cloud`, `external`) and `WinrmAuth` are gone: a backend builds its own
  with `Access::new`, from `inventory::{vars, winrm_vars, WINRM_PATIENCE, WINDOWS_OVER_SSH}`.
  New: `controller::{NAME, INSTALL_ANSIBLE, PLAYBOOK_ENVIRONMENT}`, `steps::{accept_env,
  accept_env_line, ACCEPT_ENV_FILE, RELOAD_SSHD, WINDOWS_PROJECT_ARCHIVE}`,
  `isoloom_manifest::SnakeName::from_label`, `isoloom_spec::validate::dns_name`,
  `isoloom_ansible::configure::role_name`. `isoloom_spec::model::TmpfsMount::mode` (and
  `Tmpfs::mode`) is a `TmpfsMode`, read once, rather than text.
- **The Ansible renderer's `ansible.windows.win_feature` task**, which no lab reached: the lab
  refuses a `packages` step on a Windows host that already exists. The renderer writes
  `ansible.builtin` and `ansible.posix` tasks only, as its docs say; reaching that step is an
  error (`isoloom_ansible::Error::WindowsPackages`, and `configure::role_files` returns a
  `Result`). `isoloom_plan::configure::Resource` is exhaustive, so a renderer handles every kind
  of step rather than dropping a new one.
- **The supported crates hold only the supported API.** `isoloom_spec::images::{VagrantBox,
  HyperVBox, vagrant, HYPERV_DEBIAN_12, QEMU_DEBIAN_12}`, the Vagrant boxes each OS boots, are the
  Vagrant backend's own; `isoloom_spec::windows::esxi_guest_os` is
  `isoloom_render::esxi::guest_os`, which the Vagrant and ESXi backends share. Items of the
  supported crates that hand out a building-block crate's types are `#[doc(hidden)]`, so not a
  promise: `Lab::plan`, `Lab::catalogue` and `isoloom_targets::backend`
  (`isoloom_targets::generate` renders a target); the docker-vm, hybrid and cloud-docker
  backends themselves are crate-internal.
- **Library items replaced or nothing outside their crate used**:
  `isoloom_spec::defaults::{apply_to_files, set_region, BUILTIN_REGIONS, builtin}` (the lab takes
  the regions: `Lab::with_regions`) and `isoloom_spec::files` (`GeneratedFile` is
  `isoloom_render`'s, re-exported by `isoloom-targets` as before);
  `isoloom_targets::resolved::{render_message_at, HostPort}`. `isoloom_terraform::hcl_builder`
  (use `hcl_quote`), `isoloom_targets::tiers::os_id` and the `isoloom_render::more_addresses`
  re-export are crate-internal.
- **Library items nothing outside their crate used**: the HCL builder moved from
  `isoloom-render` into `isoloom-terraform`, crate-internal (`isoloom_terraform::hcl_quote`
  quotes a string), Ruby's quoting
  into `isoloom-vagrant` (`isoloom_vagrant::ruby_quote`); `isoloom_render::configure::{powershell,
  shell}`, `boot::{service, Kind}` and further render, plan, spec, ansible and targets functions
  are crate-internal; `isoloom_plan`'s `lab`, `outside`, `requirements` and `storage` modules
  and `isoloom_spec`'s `clones` and `error` modules are private (their types stay at the crate
  root); `isoloom_spec` no longer re-exports `Declared`, `Dns`, `KNOWN_OS`, `Network`, `Port`,
  `Reach`, `Resources`, `Shape` or `Vlan` at its root (`isoloom_spec::model` has them).
- **The dvwa and juice-shop catalogue entries** (security-training apps: a lab names their images
  itself). A spec with `service: dvwa` or `service: juice-shop` is refused with
  `unknown-reference`; `app: { image: ... }` gives the same container.
- **The Vagrantfile's hook for the runner's ad-hoc VM.** A Vagrantfile no longer carries
  `IsoloomAdHoc` (its `ADHOC_*` constants and the loader of `<VAGRANT_DOTFILE_PATH>/adhoc/*.rb`),
  and on QEMU a network's hub no longer keeps a spare port for that VM (`isoloom-access` is gone
  from `QEMU_HUBS`). The runner no longer stands up a VM of its own on a lab that declares no
  `access: true` machine: a lab's own access machine is unchanged, and a program that wants
  another machine adds it to the spec as an ordinary lab machine.
  `isoloom_manifest::access::DEFAULT_BOX` and `DEFAULT_ARM64_BOX`, which only that VM used, are
  removed too. The unreleased `hostname:` and `image:` of `IsoloomAdHoc.define` go with it.
- **`Spec::with_cloud_outputs`, `Spec::cloud_message` and `Copy::is_folder`**, which nothing in
  Isoloom called but their own tests, and the public `secrets::windows::command_line` (now
  test-only). `GuestCompose::empty` left the API: tests of the crates above build an empty
  guest with `isoloom_render::test_support::empty_guest`, behind the `test-support` feature.
- **`isoloom_plan::configure::{Configure, Handoff, OutPath}` and the plan's `Error::UnknownTool`
  and `Error::Unpaired`.** They described choosing a CM tool per target (`--configure`,
  `overrides.<target>.configure`), which no command or spec key ever offered: each target renders
  its machines' configuration its own way.
- **Run manifest values Isoloom never writes**: the `vagrant_ssh` and `winrm` transports of a
  guest delivery, the `dotenv` state-file format, the `generated` slot kind, the `ssh` and
  `credential` output roles, the `static` output source and the `minutes_from_now` expiry unit
  (`schemas/run-manifest-v1.schema.json` regenerated). A manifest holding one is refused.
- **`isoloom_compose::start_plan`**, which read a Compose file's start plan back from its text
  for a parity test, and `isoloom_compose::Error::Unreadable` with it; `StartPlan` is internal
  now (the run manifest's `up` is how to start the file). Also out of the public API, as nothing
  outside their crate used them: `isoloom_compose::{ENVIRONMENT_LABEL, MANAGED_LABEL}`,
  `isoloom_kubernetes::SECRETS`, `isoloom_catalogue::fill_contract`, `isoloom_spec::load_with`
  (`load_profiled(dir, None, sets)` does the same), `isoloom_plan::problems_in` (tests compose
  `Lab::parse` and `Lab::problems`), and `isoloom_render::steps::{DOCKER_VERSION,
  COMPOSE_VERSION, DOCKER_APT_KEY_SHA256}`, whose `INSTALL_DOCKER` is now `install_docker()`,
  built from them. Items only their own file used are private: `inventory::{CONTROLLER_KEY,
  winrm_vars, python_literal, host_vars_suffix}`, `container::host_folders::VM_ROOT`,
  `secrets::windows::{PLACE_SCRIPT, PLACE_TASK}`, `isoloom_spec::windows::expects_tpm`,
  `profile::valid_name`, `syntax::placeholder::Reference::allowed_in` and `FileSource::is_value`.
- **`isoloom_targets::matrix::Row::is_field`**, which only the matrix's own tests called.
- **`isoloom_manifest::access::DEFAULT_IMAGE`** (Kali's image), which nothing read: an access
  machine's Compose service runs its planned image (its OS's or `--images`'), and one with
  neither (no `os`) has no image at all.
- **More items only their own crate used**, now crate-internal (nothing outside it, Isoloom's
  consumers included, named them): `isoloom_ansible::configure::role_name`,
  `isoloom_catalogue::{Catalogue::shared_daemons, ContractCheck::runs_in, Release::os_list,
  Release::runs_on, conformance::FACT_PREFIX}`, `isoloom_plan::{DaemonTable::shipped_by,
  configure::unstarted, checks::HTTP_MAX_REDIRECTS}`, `isoloom_manifest::SUPPORTED_VERSION`,
  `isoloom_render::{configure::{rendered_path, uses_library, cloud_init::gz_b64},
  constraints::linux_prelude, inventory::host_value, ipv6::egress_rule, trunks::vm_commands,
  secrets::{DELIVERY_TIMEOUT, PLACE_SERVICE, windows::{BOOTSTRAP, place_first}}}`, `isoloom_spec::{Host::text_vars, model::{mapping_id, DEFAULT_FILE_MODE,
  SECRETS_DIR, TOOL_RECIPES, ULIMITS}, syntax::placeholder::Reference::is_run_time, validate::{DOCKER_BLOCK,
  CONTAINER_SYSCTLS}}` and `isoloom_targets::{Matrix::column_tiers,
  resolved::with_published}`; `Row::used_by` is the matrix tests' only. The cloud user-data caps
  (`isoloom_render::configure::cloud_init::{Limit, TooBig}`) moved into `isoloom-terraform`,
  crate-internal.
- **Library items nothing outside their crate used** (no dependent crate either):
  `isoloom_spec::syntax::reboots`, `Problem::section` (both the syntax's and
  validation's) are gone; `Lab::lowered`, the runner's side of secret delivery
  (`isoloom_render::secrets::receive`, `secrets::windows::{receive, powershell_args, input}`) and
  the matrix's `Authored` and `Matrix::cell` are test-only; `isoloom_targets::decision`, the
  matrix's `columns`, `rows`, `Row` and `Cell`, `isoloom_render::configure::supervisor`,
  `isoloom_plan::ansible`, `PortKind::tls`, `isoloom_render::secrets::KEPT_DIR` (and Windows'),
  the configure libraries' `LIBRARY`, `LIBRARY_PATH` and `library_file`,
  `network::trunks::vms` (the Linux VMs' set-up reads it)
  are crate-internal; `isoloom_spec::derive`, `isoloom_spec::model::after_drive`,
  `isoloom_catalogue::value_file` and `isoloom_plan::configure::codename` leave their re-exports.
- **`isoloom_plan::checks::{parse_line, Line}`**, the reader of a runner's lines, which only
  tests called: `isoloom_manifest::CheckLine::parse` reads them, its `Pass`, `Fail` and `End`
  with named fields.

## [1.0.9] — 2026-11-08

### Added

- **The runner can add a machine to a running `vagrant` environment.** As GNS3 adds a node to a
  live topology: every Vagrantfile now carries `IsoloomAdHoc`, with what a VM needs to join each
  lab network on each provider (its name on the hypervisor, its netmask, the lab machines' names
  for the VM's hosts file, this host's default box), and loads the definitions the runner writes
  under the run's state folder (`<VAGRANT_DOTFILE_PATH>/adhoc/*.rb`) at the end of
  `Vagrant.configure`. A definition is one `IsoloomAdHoc.define(config, name, network:, ip:,
  box:)` line, `autostart: false`: `vagrant up` never starts it, the runner boots it alone while
  the lab runs and destroys it alone. This is how a VM lab whose spec declares no `access: true`
  machine gets its attack VM (Isothrum 1.0.5). Its default box follows the host's CPU as OS images
  do: Kali's `kalilinux/rolling` on x86, the Debian cloud image on Arm (Kali's box has no arm64
  build). Hyper-V, ESXi and UTM give a late VM no lab network this way.

### Changed

- **On QEMU every lab network links its VMs through a hub.** Two VMs on a network were a socket
  pair (one listening, the other connecting), which left a VM added later no way in: the hub now
  serves every network, with one port kept for the runner's ad-hoc VM (`isoloom-access` in
  `QEMU_HUBS`), reserved when the Vagrantfile is written.

### Fixed

- **A container lab in a VM boots on QEMU.** The docker-vm helper VM kept `generic/debian12` on
  the QEMU provider, whose libvirt build never comes up under vagrant-qemu (the VM starts, SSH
  never answers, `vagrant up` gives up after the boot timeout). On QEMU the helper now boots the
  Debian cloud image the Vagrant target's VMs use there (`cloud-image/debian-12`), with its 10 GB
  disk grown to 40 GB for Docker's images and the lab's volumes.
- **A VM's fixed forwarded ports no longer fail as collisions on macOS 27.** Vagrant's own check
  of a host port before forwarding it (`Socket.tcp` with a timeout) reads every port as in use on
  macOS 27 (Ruby bug #22223: a refused connection hands back a socket), so a docker-vm or VM lab
  with a fixed published port failed at "forwarded port … is already in use" before its VM
  booted, on UTM, VirtualBox, Parallels and VMware alike. Every generated Vagrantfile now
  corrects that check on a Mac, reading the socket's own error.
- **A Docker host on an Arm CPU runs a lab's x86 images.** A lab's images are built for x86
  unless its spec says otherwise, and a docker-vm helper VM on an Apple Silicon Mac (UTM, QEMU)
  or an Arm cloud VM had no way to run them: the lab's probe failed with `exit 255` right after
  the images were built. The Docker host's set-up now installs QEMU's user-mode emulation
  (`qemu-user-static`, registered with binfmt) on a non-x86 Debian or Ubuntu host, as Docker
  Desktop provides on its own.

## [1.0.8] — 2026-11-07

### Fixed

- **Cloud-docker creates the `sshd` drop-in directory before writing to it.** The run manifest
  wrote the `AcceptEnv` drop-in to `/etc/ssh/sshd_config.d/` without first ensuring the directory
  exists, so a bare VM without it failed the setup. The directory is now created before the
  drop-in is written.
- **The QEMU docker-vm helper VM's SSH forward takes a chosen free host port.** The forwarded SSH
  port was left to collide; it is now bound to a free host port picked ahead of time, matching how
  the other providers forward it.

### Changed

- **Isothrum references point at the new `Isothrum` GitHub org.** The runner moved to its own
  organisation, and the references across the workspace follow it.
- **Release tags now gate on tests and the quality ratchet before publishing.** Pushing a release
  tag runs the full test suite and the quality ratchet first, so a red tree can no longer publish.

## [1.0.7] — 2026-11-06

### Fixed

- **docker-vm runs on QEMU and Hyper-V.** The helper VM's box was `bento/debian-12`, which ships
  only VirtualBox, VMware and Parallels builds, so running a container lab in a VM on QEMU or
  Hyper-V could not find the box. It is now `generic/debian12`, which has a build for every
  provider the docker-vm supports (VirtualBox, VMware, Parallels, libvirt, QEMU and Hyper-V); UTM,
  which has none, takes `utm/bookworm`.

## [1.0.6] — 2026-11-06

### Fixed

- **A container lab whose every published port is `fixed:` can start with the embedder's "pin the
  ports" option.** The Compose manifest declared `ISOLOOM_PUBLISH_FIXED` only when a lab had a
  random (ephemeral) port, so passing it to an all-fixed lab failed with "isn't a param of this
  manifest". It is now declared whenever a lab publishes any port (a no-op where a port is already
  pinned to its `publish:` number).
- **Cloud-docker delivers the launch's input values to the containers.** The VM a cloud-docker run
  creates is set up bare over SSH, so its `sshd` dropped the variables the runner forwards
  (`SendEnv`), and a container that reads an input (e.g. a launch token) failed to start with the
  variable "is not set". The run manifest now tells the VM's `sshd` to accept them (`AcceptEnv`)
  before the containers start, as docker-vm on Proxmox already does through cloud-init.

## [1.0.5] — 2026-11-05

### Added

- **A local VM lab's published ports get a free host port, picked by the runner** (paired with
  Isothrum 1.0.3). A privileged port (80/443) no longer needs administrator rights to forward, and
  two labs that publish the same port no longer collide. Opt back into the fixed numbers with
  `ISOLOOM_PUBLISH_FIXED`.

## [1.0.4] — 2026-11-04

### Changed

- A Compose setup job is given the project at `/opt/isoloom`, as the VMs have it.

## [1.0.3] — 2026-11-03

### Added

- **Per-target resource totals** — `isoloom_spec::totals_for(spec, target)` sizes each machine the
  way the chosen target runs it (a container reserves less memory and disk than a VM), so the same
  spec reads lighter on the Docker targets than on the VM ones. The existing `totals` keeps
  reporting the all-VM figure (the heaviest form). Lets a consumer show a lab's minimum to run as a
  Docker-to-VM range.

## [1.0.2] — 2026-10-27

### Added

- **A container machine can declare both `app.image` and `app.build`** — the Compose
  `build:`+`image:` combination. The build is tagged with the published image name, so a
  developer builds and tags it locally while a student pulls the pre-built image. The former
  rule that a machine used *either* `image` *or* `build` is relaxed; a machine that still gives
  only one behaves exactly as before.
- **A lab that publishes a built image now pulls it before `up`.** When a machine publishes an
  image it also builds, the Docker run does `docker compose pull --ignore-pull-failures` first
  and `up` drops `--build`: a present published image is used as-is and only a missing one is
  built from its context (pull-if-available-else-build). A lab that only builds locally keeps
  `--build` and gains no pull step, so an author's edits always rebuild. The same treatment
  applies to the Docker-in-VM guest path.
- **libvirt boxes for Windows Server 2016 and 2019**, so Windows VM labs deploy on
  vagrant-libvirt (KVM); the StefanScherer boxes those versions mapped to are
  VirtualBox/VMware-only. (2022/2025/10/11 already had libvirt builds.)

## [1.0.1] — 2026-10-18

### Fixed

- **A lab with an access machine now passes `isothrum check` on Docker.** The Compose check
  runners wrongly depended on the access box (and its routes), which live in the on-demand
  `access` profile; running the checks with just the `check` profile made `docker compose`
  reject the project ("depends on undefined service"). Check runners no longer wait on the
  access box, and a check that runs *from* the access position uses the `check`-profile stand-in
  (an idle container at the box's addresses) rather than the box itself. Affects every target
  that renders Compose (docker, docker-vm, cloud-docker).

## [1.0.0] — 2026-10-18

The first stable release. It is a ground-up rebuild of the 0.x preview: a single,
tool-neutral spec that converts to every supported IaC and configuration-management
tool, with no runtime. The `0.11.x` series on crates.io were the release candidates
for this release.

**Isoloom 1.0 does not read 0.x specs.** There is no compatibility layer and no
`isoloom migrate`: an old spec fails validation with an error naming the unknown
field. See [`docs/guide/migrating-to-1.0.md`](docs/guide/migrating-to-1.0.md) for the field-by-field
changes and before/after examples.

### Added

- **One spec, one form per machine.** A machine declares *what* it is — an `os` plus
  either a `service` from the catalogue (with typed `with:` settings) or a custom `app`
  (an own `image`, or a `build` recipe) — and never *how* a platform runs it. Each
  target decides the delivery: an official or built container image on container targets,
  a fresh VM plus a configuration role on VM targets.
- **Name-keyed `ports:`.** Ports are a map keyed by name (`ports: { web: { port: 80,
  protocol: http, publish: 8080 } }`). The name is used everywhere downstream: Compose
  labels, Terraform outputs, the resolved snapshot, and the run manifest
  (`${published.<machine>.<name>}`), and it fills message placeholders such as
  `{{ machines.web.ports.web.url }}`.
- **`inputs:` and file delivery.** Values given at each start (a flag, a launch token)
  are declared under `inputs:` and are sensitive by default. A sensitive input reaches a
  machine as a file (`files: [{ path, input }]`), never as an environment variable; a
  non-secret input can be placed in `environment:` explicitly. Values never land in a
  generated file.
- **`setup:`** — the once-at-start seed steps for a machine, rendered the same way on the
  container and VM forms.
- **The configuration model.** `app.steps:` carries a typed, tool-neutral resource model
  (packages, users and groups, files and templates, copies, commands with an
  already-done guard, firewall rules and services). It renders to Ansible, cloud-init,
  shell/PowerShell and Dockerfile, with the container and VM forms kept at parity by
  construction.
- **The catalogue.** `isoloom-catalogue`: data-driven service entries (a container form,
  a VM form, and a parity contract), release matching, typed `with:` settings, and
  `cargo xtask catalogue refresh` / `catalogue check` to keep pins current.
- **`isoloom verify`.** Every generated file is run through its format's official
  validator (Compose, Terraform + tflint, Vagrant, kubeconform + Helm, cloud-init,
  hadolint, shellcheck, and more), with a pinned toolchain image and a tracked baseline.
- **The capability matrix and tiers.** `isoloom matrix` shows, per target, what each spec
  field becomes (generated, refused with the reason, or not applicable), worked out from
  the generators themselves, plus each target's tier (how far it has been proven by real
  runs). Generated to `docs/matrix.md`.
- **The egress seal.** An `internet: false` network is a real guarantee. On cloud targets
  it is sealed at the network level by a `seal` step the runner applies once the
  environment is ready, and it fails closed. A machine may acknowledge a best-effort seal
  with `machines.*.seal: best-effort` (needed only for a privileged container on an
  offline network).
- **The run manifest.** Each target emits a versioned `run.json` next to its files: native
  commands and their order, readiness criteria, outputs (addresses, host ports, URLs),
  how to run checks, and secret slots (names and destinations, never values). It is the
  contract the Isothrum runner consumes.
- **Six clouds.** `cloud-vm`, `cloud-docker` and `cloud-services` on AWS, Azure, GCP,
  DigitalOcean, Linode and Oracle Cloud, each through Terraform/OpenTofu with the
  provider's own CLI credentials and its native secret store (with a documented SSH
  guest-delivery fallback where a store doesn't fit).
- **`isoloom import`** drafts an `isoloom.yml` from native files you already have.
- **Cross-platform output.** The CLI ships for macOS, Windows and Linux, and generated
  output runs from all three hosts (no `sh`-only `local-exec`, no baked-in host path
  separators or line endings).

### Changed

- **Rearchitecture into a lowering front end.** The new spec (`isoloom-spec::Spec`) is
  parsed and checked, then *lowered* per target into the plan IR, which carries the
  container and VM forms. The backends (Compose, Kubernetes/Helm/Kustomize, Vagrant,
  Terraform, Ansible) and their 800+ tests keep guarding the output. Crates are grouped
  under `core/`, `backends/`, `tools/`, `targets/` and `cli/`, with a one-way dependency
  direction enforced by a test.
- **`isoloom-external` is now `isoloom-ansible`.** Existing hosts become an Ansible
  inventory plus playbooks.
- **Run manifest: the top-level `lab:` key is now `environment:`** (`name`, `instance`,
  `message`; same shape). The manifest is a general-purpose contract, so it says environment,
  as the spec does. A manifest still carrying `lab:` is rejected as an unknown field.
- **`Version` ordering is semver-correct.** The internal `Version` newtype now compares its
  numbers numerically (so `2.14.0 > 2.9.0`, and a pre-release sorts before its release)
  instead of lexicographically. Generated output is unchanged.
- **Dev tasks are `cargo xtask` commands**, not shell scripts, so they run the same on
  macOS, Windows and Linux.

### Removed

- **The runtime.** `isoloom-runtime` and the runtime half of the CLI
  (`run`/`test`/`down`/`status`/`connect`/`exec`/`capture`/`reset`/`provision`, the
  registry, JSON lifecycle events, run-time secret delivery and Isoloom-executed checks)
  are gone. Isoloom converts; the Isothrum runner runs.
- **`isoloom-coverage`** (the 30-table format-coverage metric and its drift job), replaced
  by the generated capability matrix and conformance against official validators.
- **Backward compatibility.** No field aliases, no deprecations, no `isoloom migrate`, and
  no tests on old specs. The `docker:` / `vm:` machine blocks and the list-shaped `ports:`
  are gone (see the migration guide).

### Security

- The Docker bootstrap installs from the official apt repository with a key pinned by
  `sha256` and a resolved version (`get.docker.com` kept only as the RPM fallback), and it
  fails closed.
- A privileged container (or `NET_ADMIN` / `NET_RAW`) is refused on an `internet: false`
  or offline network unless it opts in with `seal: best-effort`, so the local seal is a
  real guarantee.
- File `mode` values are quoted in the generated configuration.
- Ansible Galaxy collections are pinned by `sha256`.
- Base cloud OS images (Proxmox, docker-vm, ESXi) are pinned to dated releases with
  checksums.
- Secrets and inputs never appear in a generated file: outputs carry references only, and
  the runner delivers the values over SSH stdin.
