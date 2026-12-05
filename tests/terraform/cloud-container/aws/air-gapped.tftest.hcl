# examples/air-gapped on AWS (cloud-container): each machine a Fargate service of one task on
# the lab's subnet, with its exact range. A machine admits its own network only; the network has
# no internet, so a network ACL seals its subnet once both services are steady (their images
# pulled) and the checks' private endpoint is there. Every run plans against mocked providers;
# the ids the assertions compare are pinned below.

mock_provider "aws" {
  override_during = plan
  source          = "./tests/mocks/aws"
}

override_resource {
  target          = terraform_data.id
  override_during = plan
  values          = { output = "t3st1d00" }
}

override_resource {
  target          = aws_vpc.env
  override_during = plan
  values          = { id = "vpc-env" }
}

override_resource {
  target          = aws_subnet.lab
  override_during = plan
  values          = { id = "subnet-lab" }
}

override_resource {
  target          = aws_security_group.store
  override_during = plan
  values          = { id = "sg-store" }
}

override_resource {
  target          = aws_security_group.app
  override_during = plan
  values          = { id = "sg-app" }
}

variables {
  allowed_cidr = "203.0.113.7/32"
}

run "the_network_is_a_subnet_with_its_exact_range" {
  command = plan

  assert {
    condition     = aws_vpc.env.cidr_block == "192.168.62.0/24" && aws_subnet.lab.cidr_block == "192.168.62.0/24" && aws_subnet.lab.vpc_id == "vpc-env"
    error_message = "the lab network must be a subnet of the environment's VPC with the spec's range, 192.168.62.0/24"
  }
}

run "each_machine_is_one_fargate_task_on_its_network_behind_its_own_group" {
  command = plan

  assert {
    condition     = aws_ecs_service.store.desired_count == 1 && aws_ecs_service.store.launch_type == "FARGATE" && aws_ecs_service.app.desired_count == 1 && aws_ecs_service.app.launch_type == "FARGATE"
    error_message = "each machine must be a Fargate service of one task"
  }
  assert {
    condition     = tolist(aws_ecs_service.store.network_configuration[0].subnets) == tolist(["subnet-lab"]) && tolist(aws_ecs_service.store.network_configuration[0].security_groups) == tolist(["sg-store"])
    error_message = "store's task must be on the lab subnet, behind store's security group only"
  }
  assert {
    condition     = tolist(aws_ecs_service.app.network_configuration[0].subnets) == tolist(["subnet-lab"]) && tolist(aws_ecs_service.app.network_configuration[0].security_groups) == tolist(["sg-app"])
    error_message = "app's task must be on the lab subnet, behind app's security group only"
  }
  assert {
    condition     = aws_ecs_service.store.wait_for_steady_state && aws_ecs_service.app.wait_for_steady_state
    error_message = "apply must wait for each service to be steady: the seal is made after them"
  }
}

run "a_machine_admits_its_own_network_and_nothing_else" {
  command = plan

  assert {
    condition     = [for r in aws_security_group.store.ingress : "${r.protocol} ${r.from_port}-${r.to_port} ${join(",", r.cidr_blocks)}"] == ["-1 0-0 192.168.62.0/24"]
    error_message = "store must admit the lab network only"
  }
  assert {
    condition     = [for r in aws_security_group.app.ingress : "${r.protocol} ${r.from_port}-${r.to_port} ${join(",", r.cidr_blocks)}"] == ["-1 0-0 192.168.62.0/24"]
    error_message = "app must admit the lab network only: it publishes no port"
  }
}

run "the_network_without_internet_is_sealed_at_its_subnet" {
  command = plan

  assert {
    condition     = tolist(aws_network_acl.sealed.subnet_ids) == tolist(["subnet-lab"])
    error_message = "the seal must hold the lab subnet"
  }
  assert {
    condition     = [for r in aws_network_acl.sealed.egress : "${r.action} ${r.protocol} ${r.cidr_block}"] == ["allow -1 192.168.62.0/24"]
    error_message = "the sealed subnet must go out to the environment's own network only"
  }
  assert {
    condition     = [for r in aws_network_acl.sealed.ingress : "${r.action} ${r.protocol} ${r.cidr_block}"] == ["allow -1 192.168.62.0/24"]
    error_message = "the sealed subnet must take traffic from the environment's own network only"
  }
}

run "the_checks_sessions_go_through_a_private_endpoint" {
  command = plan

  assert {
    condition     = aws_vpc_endpoint.isoloom_exec.vpc_endpoint_type == "Interface" && aws_vpc_endpoint.isoloom_exec.private_dns_enabled && tolist(aws_vpc_endpoint.isoloom_exec.subnet_ids) == tolist(["subnet-lab"])
    error_message = "the checks stand on a sealed network: their sessions must reach AWS through a private endpoint on the lab subnet"
  }
  assert {
    condition     = aws_ecs_service.store.enable_execute_command && aws_ecs_service.app.enable_execute_command
    error_message = "checks stand on both machines: their services must take ECS Exec"
  }
}

run "the_outputs_name_the_machines_and_how_to_run_the_checks" {
  command = plan

  assert {
    condition     = output.machines == { app = "app.air-gapped.internal", store = "store.air-gapped.internal" }
    error_message = "`machines` must give each machine's name in the environment's domain"
  }
  assert {
    condition     = sort([for c in output.checks : "${c.position} ${c.service} ${c.container}"]) == sort(["app app isoloom-check", "store store isoloom-check"])
    error_message = "`checks` must name each position's runner: the check container in that machine's service"
  }
}
