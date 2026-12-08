# Clouds: `cloud-vm`, `cloud-docker` and `cloud-container`

- **`cloud-vm`**: one cloud VM per machine, set up by the machine's steps, on AWS, Azure, Google
  Cloud, DigitalOcean, Linode or Oracle Cloud. `.isoloom/cloud-vm/<cloud>/`, one Terraform module
  per cloud that can take the environment.
- **`cloud-docker`**: the `docker` target's containers on one cloud VM, on the same six clouds.
  `.isoloom/cloud-docker/<cloud>/`.
- **`cloud-container`**: each container on the cloud's managed container service, with no VM to
  keep: AWS (ECS Fargate), Azure (Container Apps) and Google Cloud (Cloud Run, narrow).
  `.isoloom/cloud-container/<cloud>/` ([below](#cloud-container)).

`cloud-services` is not supported in Isoloom 3.0: a spec with `cloud:` is refused.

Each cloud's module is checked by `terraform validate`, `tflint` and `terraform test` (every
provider mocked); `cloud-docker`'s Compose file by `docker compose config` too. `isoloom targets` says which clouds can
take an environment and why the others can't (DigitalOcean takes one machine on one network for
`cloud-vm`; Windows runs on AWS and Azure only).

## Prerequisites

- Terraform 1.6 or later and an OpenSSH client ([tool versions](../../reference/tool-versions.md)).
- An account on the cloud, and the credentials below in your environment.
- Your public IP, or the range your connections come from, for `allowed_cidr`.
- An SSH key pair: the machines let in `ssh_public_key`, and Terraform signs in with its private
  half (`ssh_private_key_file`) to bring the project in and wait for the set-up.

Isoloom only writes files; it calls no cloud API. `terraform apply` alone brings the environment
to ready, with no runner:

- **`cloud-vm`**: each Linux machine sets itself up from its user data. For each one (and the
  controller), a `terraform_data.isoloom_ready_<machine>` signs in over SSH, uploads the project
  (archived where Terraform runs, `.isoloomignore` honoured) and waits for the set-up's end: it
  reads `/var/lib/isoloom/ready` (`isoloom-ready/1`), after `cloud-init status --wait`, and fails
  the apply with the end of `/var/log/isoloom-setup.log` when a step failed. A machine whose
  set-up restarts it is waited for again once it is back.
- **`cloud-docker`**: the Docker host's user data installs Docker and starts the Compose file
  (`docker compose … up -d --wait`) once Terraform has brought in the project and the Compose
  file's folder; `terraform_data.isoloom_ready_docker_host` waits for it the same way.
- Then the networks without internet are sealed (below), in the same apply.

## Credentials

Each cloud's own Terraform credentials, from the environment of whoever applies the module, never
a machine or a generated file.

| Cloud | Environment | Module variables |
|---|---|---|
| AWS | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN` (optional), or `AWS_PROFILE` | `region` |
| Azure | `ARM_CLIENT_ID`, `ARM_CLIENT_SECRET`, `ARM_TENANT_ID` (or `az login`), `ARM_SUBSCRIPTION_ID` | `subscription_id`, `region` |
| Google Cloud | `GOOGLE_CREDENTIALS` or `GOOGLE_OAUTH_ACCESS_TOKEN` (or `gcloud auth application-default login`) | `project`, or `billing_account` (and `org_id`) for a project of its own; `region` |
| DigitalOcean | `DIGITALOCEAN_TOKEN` | `region` |
| Linode | `LINODE_TOKEN` | `region` |
| Oracle Cloud | the OCI CLI's `~/.oci/config` | `compartment_id`, `config_file_profile`, `region` |

Every module also takes `allowed_cidr`, `ssh_public_key` and `ssh_private_key_file` (required),
and `expires_at`.

The values given at launch are variables of their own, named as Compose and the Vagrantfile read
them, so one environment of values starts every format (`TF_VAR_<name>`, or `-var`):

- each input (`inputs:`) a machine reads, under its own name: sensitive unless the spec marks it
  `sensitive: false`, empty when not given;
- each secret a machine gets as a file (`secrets:`), as `ISOLOOM_SECRET_<NAME>` (`db-password` is
  `ISOLOOM_SECRET_DB_PASSWORD`): sensitive, with no default, so Terraform refuses to apply without
  it.

A machine's user data writes them in place (the inputs file, its secret files), so they are in
the cloud's copy of the user data. Terraform stores sensitive values in its state, as it does for
every variable.

Prefer short-lived credentials: an assumed role (AWS), a workload identity or service principal
with a federated credential (Azure), a service account impersonated or federated (Google Cloud).

## Least-privilege permissions

These are outlines of what the generated modules create, to start a policy from; check them with
your security team and tighten them with tags or a dedicated account, subscription, project or
compartment.

### AWS

The modules create a VPC (with extra CIDR blocks), subnets, an internet gateway, route tables,
security groups, network interfaces, Elastic IPs, a key pair, EC2 instances, and a Route 53
private hosted zone when the spec names machines (`dns`). An IAM policy outline:

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Sid": "IsoloomEc2",
      "Effect": "Allow",
      "Action": [
        "ec2:Describe*",
        "ec2:CreateVpc", "ec2:DeleteVpc", "ec2:ModifyVpcAttribute",
        "ec2:AssociateVpcCidrBlock", "ec2:DisassociateVpcCidrBlock",
        "ec2:CreateSubnet", "ec2:DeleteSubnet", "ec2:ModifySubnetAttribute",
        "ec2:CreateInternetGateway", "ec2:DeleteInternetGateway",
        "ec2:AttachInternetGateway", "ec2:DetachInternetGateway",
        "ec2:CreateRouteTable", "ec2:DeleteRouteTable", "ec2:CreateRoute", "ec2:DeleteRoute",
        "ec2:AssociateRouteTable", "ec2:DisassociateRouteTable",
        "ec2:CreateSecurityGroup", "ec2:DeleteSecurityGroup",
        "ec2:AuthorizeSecurityGroupIngress", "ec2:AuthorizeSecurityGroupEgress",
        "ec2:RevokeSecurityGroupIngress", "ec2:RevokeSecurityGroupEgress",
        "ec2:CreateNetworkInterface", "ec2:DeleteNetworkInterface",
        "ec2:AttachNetworkInterface", "ec2:DetachNetworkInterface",
        "ec2:ModifyNetworkInterfaceAttribute",
        "ec2:AllocateAddress", "ec2:ReleaseAddress",
        "ec2:AssociateAddress", "ec2:DisassociateAddress",
        "ec2:ImportKeyPair", "ec2:DeleteKeyPair",
        "ec2:RunInstances", "ec2:TerminateInstances", "ec2:StopInstances", "ec2:StartInstances",
        "ec2:ModifyInstanceAttribute",
        "ec2:CreateTags", "ec2:DeleteTags"
      ],
      "Resource": "*"
    },
    {
      "Sid": "IsoloomPrivateDns",
      "Effect": "Allow",
      "Action": [
        "route53:CreateHostedZone", "route53:DeleteHostedZone", "route53:GetHostedZone",
        "route53:ListHostedZones", "route53:ChangeResourceRecordSets",
        "route53:ListResourceRecordSets", "route53:GetChange",
        "route53:ChangeTagsForResource", "route53:ListTagsForResource"
      ],
      "Resource": "*"
    }
  ]
}
```

Narrow it with a condition on the `managed-by = isoloom` tag where the action supports one, and
with an AWS Budgets action on the account. A Kali machine boots a Marketplace image, whose terms
the account accepts once.

### Azure

The modules create a resource group per environment and, in it, a virtual network, subnets,
network security groups, route tables, public IPs, network interfaces, managed disks, Linux or
Windows VMs, and a private DNS zone. The built-in **Contributor** role on the subscription is the
simple choice; a custom role needs `Microsoft.Resources/subscriptions/resourceGroups/*`,
`Microsoft.Network/*` (virtual networks, NSGs, route tables, public IPs, NICs, private DNS zones)
and `Microsoft.Compute/*` (virtual machines, disks). `cloud-container` creates a Container Apps
environment and its apps instead of VMs: `Microsoft.App/*`, with the `Microsoft.App` resource
provider registered on the subscription.

### Google Cloud

With an existing `project`: **Compute Admin** (`roles/compute.admin`) for the networks, subnets,
routes, firewall rules, disks and instances, **DNS Administrator** (`roles/dns.admin`) for the
private zone, and **Service Usage Admin** (`roles/serviceusage.serviceUsageAdmin`), since the
module enables the Compute and DNS APIs. With no project, the module creates one per environment,
billed to `billing_account` and deleted with it: that also needs **Project Creator** on the
organization or folder and **Billing Account User** on the billing account. `cloud-container`
creates a Cloud Run service: **Cloud Run Admin** (`roles/run.admin`), and the module enables the
Cloud Run API.

### DigitalOcean, Linode, Oracle Cloud

- **DigitalOcean**: a personal access token with read and write on droplets, VPCs, firewalls and
  SSH keys (a custom-scoped token).
- **Linode**: a personal access token with read/write on Linodes, VPCs, firewalls and volumes.
- **Oracle Cloud**: a user or group whose IAM policy lets it `manage virtual-network-family`,
  `manage instance-family` and `manage dns` in the environment's compartment, and `read`
  `instance-images`.

## Regions

The built-in regions are all in Europe (Paris where the cloud has a region there, else the
nearest):

| Cloud | Default region |
|---|---|
| AWS | `eu-west-3` (Paris) |
| Azure | `swedencentral` |
| Google Cloud | `europe-west9` (Paris) |
| DigitalOcean | `fra1` (Frankfurt) |
| Linode | `fr-par` (Paris) |
| Oracle Cloud | `eu-paris-1` |

Change one for everything you generate in your defaults (`~/.isoloom/defaults.yml`), for one
project in `isoloom.defaults.yml`, or for one command:

```sh
isoloom generate -s defaults.cloud.aws.region=us-east-1
ISOLOOM_CLOUD__AZURE__REGION=westeurope isoloom generate
```

The region becomes the default of the module's `region` variable, so `-var region=...` at apply
time overrides it too ([configuration](../../reference/configuration.md#defaults)).

## Network exposure

- Every machine gets a public IP address (AWS also an Elastic IP for a machine on several
  networks), so Terraform (and you) can reach it over SSH.
- SSH (22), WinRM (5985, Windows machines) and the published ports accept connections only from
  `allowed_cidr`. Nothing else is open to the whole internet but, on Oracle Cloud, ICMP's
  "fragmentation needed" (and ICMPv6's "packet too big"), which path MTU discovery needs. Set
  `allowed_cidr` to your address (`/32`) or your egress range, never `0.0.0.0/0`.
- An `internet: false` network is sealed once the machines are set up, in the same apply: the
  closing resources wait for every `isoloom_ready_<machine>`. AWS attaches a network ACL to its
  subnets (out to the environment's networks and `allowed_cidr` only), Azure a security group to
  its subnets (no internet out), Google Cloud deny rules above its machines' allow rules, Oracle
  Cloud a route table with no way to the internet. SSH from `allowed_cidr` and the published ports
  keep working. DigitalOcean's and Linode's firewalls only allow, and each machine's is made with
  it, so nothing made after the set-up could close it: those two clouds refuse a network without
  internet.

See [security considerations](../../explanation/security.md#public-ip-addresses-on-cloud-vms).

## Cost

Isoloom doesn't know your prices and bills nothing. What it gives you to keep costs in check:

- **Sizes** follow each machine's `resources` (1 CPU, 1024 MB and 20 GB by default for a VM):
  `cloud-vm` picks the smallest instance type with as many vCPUs as the machine's CPUs, as much
  memory, the disk where the size fixes it (DigitalOcean, Linode), a network interface per network
  and, on AWS, room for the addresses of its busiest interface (AWS `t3.micro` and up, Azure
  `Standard_D2als_v6` and up (deployable on a new subscription, with no quota request), Google `e2-small` and up, DigitalOcean `s-1vcpu-1gb` and up, Linode
  `g6-nanode-1` and up). The controller, on every network, gets an interface on each. Oracle's
  `VM.Standard.E4.Flex` is sized to fit: an OCPU per two CPUs or per 8 GB, whichever is more. A
  machine bigger than a cloud's largest size is refused, not silently shrunk. `cloud-docker` sizes its one VM from the
  containers' total memory, and the size is a module variable (`instance_type`, `size`,
  `machine_type` or `type`), except on Oracle Cloud, whose shape takes its OCPUs and memory from
  that total, with no variable. `isoloom resources` adds up what the machines ask for.
- **Expiry.** A runner gives a run an expiry (Isothrum: 240 minutes by default; `isothrum up
  --lifetime` changes it) and sets `expires_at`: every resource is tagged `isoloom-expires-at`, and the
  machines shut themselves down at that time (an AWS `cloud-vm` instance that shuts itself down is
  terminated). A stopped machine stops most compute charges, not disks or addresses: `isothrum reap` removes the recorded runs past their expiry. Run it on a schedule. Applied by hand,
  `expires_at` is empty: no end.
- **Tags.** Every resource carries `managed-by = isoloom`, `isoloom-environment` and
  `isoloom-instance` (labels on Google Cloud), so a cost report can group by environment. The
  spec's `tags:` map adds your own cost-allocation tags to every resource.
- The best guard is the cloud's own: a budget with an action (AWS Budgets, Azure cost alerts,
  Google Cloud budgets) on a dedicated account.

## Generate and run

```sh
isoloom generate --target cloud-vm
export AWS_ACCESS_KEY_ID=... AWS_SECRET_ACCESS_KEY=...
export TF_VAR_allowed_cidr="$(curl -fsS https://checkip.amazonaws.com)/32"
export TF_VAR_ssh_public_key="$(cat ~/.ssh/id_ed25519.pub)" TF_VAR_ssh_private_key_file=~/.ssh/id_ed25519
terraform -chdir=.isoloom/cloud-vm/aws init
terraform -chdir=.isoloom/cloud-vm/aws apply    # ends once every machine is set up
terraform -chdir=.isoloom/cloud-vm/aws output checks
terraform -chdir=.isoloom/cloud-vm/aws destroy
```

The checks run on the machines over SSH: the `checks` output gives each position's machine, its
address, its user and the command (`cd /opt/isoloom && … sh .isoloom/cloud-vm/checks/<position>.sh`,
the runner scripts Terraform brought in with the project). A runner such as
[Isothrum](https://github.com/Isothrum/isothrum) runs the same commands, with no contract of its
own.

## `cloud-container`

The containers on the cloud's own container service: no VM, no SSH key, nothing to patch. Each
cloud's module is written from what its service can run, feature by feature: `isoloom targets`
names what a spec asks for that a cloud can't give, and [the matrix](../../matrix.md) has every
feature's answer. AWS goes furthest; Azure's Container Apps carries less between machines, and
Google Cloud's Cloud Run runs one HTTP machine with no checks.

Every machine names a **published image** (`app.image`): the service pulls it, and nothing is
built in the cloud. A machine with only `app.build` is refused; build and push the image first
(Docker Hub or any registry the service can pull from), and name it beside the build.

A service picks each machine's address, so the spec's addresses aren't kept: machines, and the
checks, reach each other by their bare names (`web`).

### AWS: ECS Fargate

`.isoloom/cloud-container/aws/` takes `allowed_cidr` and `region` only.

- **Machines.** One ECS service of one task per machine. `terraform apply` ends once every
  service is steady: its task running, and healthy when the machine has a `healthcheck`.
  `depends_on` orders the services.
- **Networks.** One VPC, each network a subnet with its exact range. Machines find each other by
  name (`web`, and `web.<environment>.internal`), registered in a private namespace the VPC
  searches.
- **`reach`** and a network's own traffic are security groups; everything else is closed.
- **Published ports** answer on one Network Load Balancer, from `allowed_cidr` only. The
  `address` and `published` outputs give its name and each port.
- **`internet: false`** networks are sealed once every service is steady (a network ACL), after
  the tasks pulled their images. A task that restarts after the seal can't pull its image again.
- **Files and secrets** are written by a container that runs before the machine; **own volumes**
  last as long as the task. **`setup` scripts** run in the machine's task once it answers, with
  the project's files, which the module puts in a bucket of the environment.
- **Checks** run through ECS Exec: the `checks` output gives each position's
  `aws ecs execute-command` line. They need the AWS CLI and its Session Manager plugin where
  they are run. Run without a terminal (a script, CI), the line needs its input kept open until
  it ends (`sleep 600 | aws ecs execute-command …`): the plugin ends the session when its input
  ends. ECS Exec doesn't give back the command's exit status, so read the result from the
  output (`isoloom-check: END …`). The cluster keeps no log of these sessions: by default
  ECS Exec copies each one to the container's log group, which a sealed network can't reach.
- **Sizes.** Each task is the smallest Fargate size that holds the machine's `resources`
  (0.25 vCPU and 512 MB at least, 16 vCPUs and 120 GB at most).

Fargate refuses, with the reason: a `privileged` machine, a machine on several networks,
`tmpfs` and `shm_size`, a machine's own `dns`, a volume two machines share, a file directly
under `/`, networks from different private ranges or smaller than a /28, a UDP port published
by a machine with no TCP port, and checks on a `read_only` machine.

```sh
isoloom generate --target cloud-container
export AWS_ACCESS_KEY_ID=... AWS_SECRET_ACCESS_KEY=...
export TF_VAR_allowed_cidr="$(curl -fsS https://checkip.amazonaws.com)/32"
terraform -chdir=.isoloom/cloud-container/aws init
terraform -chdir=.isoloom/cloud-container/aws apply    # ends once every service is steady
terraform -chdir=.isoloom/cloud-container/aws output checks
terraform -chdir=.isoloom/cloud-container/aws destroy
```

### Azure: Container Apps

`.isoloom/cloud-container/azure/` takes `allowed_cidr`, `region` and `subscription_id`
(default: `ARM_SUBSCRIPTION_ID`).

- **Machines.** One Container App of one replica per machine, in a Container Apps environment
  of the Consumption profile. `depends_on` orders the apps.
- **Network.** One network: a virtual network whose subnet has its exact range (a /27 at
  least), given to the environment. The apps reach each other through the environment's
  ingress, by name, on the one port each declares: plain HTTP on 80 is routed by the app's name,
  any other port is TCP on its own number (one app per TCP port in the environment). Nothing
  else between machines gets through, and Container Apps has no rule between networks, so a
  spec with several networks is refused.
- **Published ports** answer on the environment's public address (an HTTP port at its app's own
  name), from `allowed_cidr` and the network only. The `address` and `published` outputs give
  them.
- **`internet: false`** seals the subnet once every app is made, after their images were pulled:
  a network security group denies the internet out, but leaves open what Container Apps itself
  needs (its registry and its front door, on HTTPS). An app that restarts after the seal can't
  pull its image again.
- **Files and secrets** are placed by an init container, their values secrets of the app; **own
  volumes** last as long as the replica.
- **Checks** run through `az containerapp exec`: the `checks` output gives each position's line.
  It runs one program with no arguments, so each runner is written as a program of its own. The
  Azure CLI needs a terminal for its input, even when nothing is typed: in a script or CI, give
  it one (`script -q /dev/null az containerapp exec …` on macOS, `script -qc '…' /dev/null` on
  Linux) and keep it open until the session ends. `az containerapp exec` doesn't give back the
  command's exit status, so read the result from the output (`isoloom-check: END …`).
- **Sizes.** Each app is the smallest Consumption size that holds the machine's `resources`, in
  quarters of a vCPU with half a GB each (a quarter and half a GB at least, 4 vCPUs and 8 GB at
  most, the check container's quarter included).

Container Apps refuses, with the reason: several networks, or one smaller than a /27; a machine
named outside Container Apps' rules; a `privileged`, arm64 or `read_only` machine; `tmpfs`,
`shm_size`, a machine's own `dns`, `working_dir`, `healthcheck`, `ulimits` or `sysctls`; `setup`
scripts and script checks (the project's files aren't brought there); a volume two machines
share; a file directly under `/`; a machine with several ports, a UDP port, a TCP port 80 or
443 that isn't plain HTTP, a port published on another number, and a TCP port two machines
share.

```sh
isoloom generate --target cloud-container
az login
export ARM_SUBSCRIPTION_ID="$(az account show --query id -o tsv)"
export TF_VAR_allowed_cidr="$(curl -fsS https://checkip.amazonaws.com)/32"
terraform -chdir=.isoloom/cloud-container/azure init
terraform -chdir=.isoloom/cloud-container/azure apply
terraform -chdir=.isoloom/cloud-container/azure output checks
terraform -chdir=.isoloom/cloud-container/azure destroy
```

### Google Cloud: Cloud Run

`.isoloom/cloud-container/gcp/` takes `billing_account` (a project of its own, deleted with it)
or `project`, and `region`.

Cloud Run is narrow, and has no column in [the matrix](../../matrix.md): it refuses the
environment every row there changes (a Redis server with no port), so its rules are here.
A service takes HTTP requests at its own URL, through Google's front end,
and its instances have no address on a network, so no machine reaches another; and it has no
exec, so nothing runs checks or opens a shell. The module takes what that leaves:

- **One machine**, serving plain HTTP on one port: a service of one instance, kept running.
- **Published**, it answers at the service's URL over HTTPS to callers allowed to invoke it
  (`curl -H "Authorization: Bearer $(gcloud auth print-identity-token)" <url>`): Cloud Run
  filters callers by who they are, not by address, so the module takes no `allowed_cidr`.
  Unpublished, it answers inside the project only. The `machines` and `published` outputs give
  the URL.
- **`internet: false`** sends all the service's traffic into a subnet of the network's exact
  range (a /26 at least) with no way out. Cloud Run pulls the image itself, outside it.
- The checks Isoloom derives (no internet from an offline network) aren't run there.

Cloud Run refuses, with the reason: more than one machine, any check of the spec's own, a
machine kept idle to work from, files, secrets and volumes, `setup` scripts, `tmpfs` and
`shm_size`, a machine's own `dns`, `healthcheck`, `ulimits` or `sysctls`, a `privileged`, arm64
or `read_only` machine, a machine on several networks, one that doesn't serve plain HTTP on one
port, one larger than 8 vCPUs and 32 GB, and an offline network smaller than a /26.

```sh
isoloom generate --target cloud-container
gcloud auth application-default login
terraform -chdir=.isoloom/cloud-container/gcp init
terraform -chdir=.isoloom/cloud-container/gcp apply -var billing_account=<id>
terraform -chdir=.isoloom/cloud-container/gcp output published
terraform -chdir=.isoloom/cloud-container/gcp destroy -var billing_account=<id>
```

## Teardown

`terraform destroy` with the same variables (or a runner's `down`). Each run's Terraform state is
local, in the module's folder or a runner's state folder ([remote state](../remote-terraform-state.md)). Leftovers of
an interrupted run are found by their tags and destroyed by `isothrum reap`. On Google Cloud, a
project created for the environment is deleted with it.
