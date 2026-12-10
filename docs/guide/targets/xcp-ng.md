# XCP-ng: `xcp-ng`

The `xcp-ng` target writes a Terraform module (`.isoloom/xcp-ng/main.tf`, provider
`xenserver/xenserver ~> 0.4.0`) that makes one VM per machine on an XCP-ng host through the
host's own API (XAPI), with no Xen Orchestra. Each network is a private network of the host, a
router VM joins them to the host's own network, and Terraform sets each machine up over SSH
through the router.

The module is checked by `terraform validate` and `tflint`. It has no `terraform test` suite:
it looks up the host's storage repository and networks through the provider's `data_items`, a
nested list Terraform's mocked providers can't fill. Run it with Terraform: `terraform apply`
waits for every machine's set-up and seals the `internet: false` networks.

## Prerequisites

- An XCP-ng host with its API on 443 and SSH on 22 for root, which lets in the key
  `xcpng_ssh_private_key_file` names.
- Terraform 1.6 or later and an OpenSSH client on the machine that runs Terraform.
- A storage repository for the disks (`sr_name`, default `Local storage`) and a host network with
  DHCP and the internet for the router's uplink (`uplink_network`, default `Pool-wide network 0`,
  the network an XCP-ng 8.3 install makes on its first interface). `xe network-list` lists the
  host's names.
- The host reaches the images' URLs. Debian 12's cloud image is the default, pinned to a dated
  build; any other OS needs an entry in `images`: a `.tar.xz` holding `disk.raw`, with
  cloud-init, and its SHA-512.

Machines run Linux on x86-64. Windows machines, data disks (`disks`) and arm64 machines are
refused (`isoloom matrix` lists what each target gives).

## Credentials

| Variable | What |
|---|---|
| `xcpng_host` | The host's name or address: its API and its SSH |
| `xcpng_username`, `xcpng_password` | The account the API signs in as (default user `root`) |
| `xcpng_ca_cert_path` | The PEM certificate the API's is checked against (the host's own self-signed one) |
| `xcpng_insecure` | `true` leaves the API's certificate unchecked (a test host's); default `false` |
| `xcpng_ssh_private_key_file` | The key the host lets root in with; empty, `ssh_private_key_file` |
| `ssh_public_key`, `ssh_private_key_file` | The key the machines are set up with |

The host's certificate, to check the API against:

```sh
openssl s_client -connect xcp-ng.example.internal:443 </dev/null 2>/dev/null \
  | openssl x509 > xcp-ng.pem
```

## Generate and run

```sh
isoloom generate --target xcp-ng
terraform -chdir=.isoloom/xcp-ng init
export TF_VAR_xcpng_password="$XCPNG_PASSWORD"   # never on the command line
terraform -chdir=.isoloom/xcp-ng apply \
  -var xcpng_host=xcp-ng.example.internal \
  -var xcpng_ca_cert_path="$PWD/xcp-ng.pem" \
  -var ssh_public_key="$(cat ~/.ssh/id_ed25519.pub)" -var ssh_private_key_file=~/.ssh/id_ed25519
```

When the apply ends, the environment is ready. The `machines` output gives each machine's
address and `ip` the router's: a machine is reached through the router
(`ssh -J isoloom@<ip> isoloom@<address>`). The checks are scripts under
`.isoloom/xcp-ng/checks/`, piped to the machine the `checks` output names, through the router.

## Security notes

The API signs in with a password; prefer an account used only for this, and check the host's
certificate (`xcpng_ca_cert_path`) rather than `xcpng_insecure`. The module's host steps run as
root in the control domain over SSH. A machine's secrets and inputs delivered as files come from
the module's variables (sensitive ones for the secrets), written by cloud-init from its seed;
Terraform stores them in its state, as it does every variable.

## Teardown

`terraform -chdir=.isoloom/xcp-ng destroy` with the same variables: the VMs, their disks, the
networks and the downloaded images go with it. XCP-ng runs have no expiry.

## Cost

None beyond your host. Each environment on one host needs its own `slot` (1 to 99): it names the
networks, the disks and the VMs, and makes the MAC addresses.
