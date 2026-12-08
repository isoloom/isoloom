# examples/air-gapped on Azure (cloud-container): each machine a Container App of one replica
# in an environment on the lab's subnet, with its exact range. store is reached over TCP on its
# own port, app over HTTP on 80, inside the environment only (nothing is published). The network
# has no internet, so a network security group seals its subnet once both apps are made. Every
# run plans against mocked providers; the ids the assertions compare are pinned below.

mock_provider "azurerm" {
  override_during = plan
}

override_resource {
  target          = terraform_data.id
  override_during = plan
  values          = { output = "t3st1d00" }
}

override_resource {
  target          = azurerm_subnet.lab
  override_during = plan
  values          = { id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/env/subnets/lab" }
}

override_resource {
  target          = azurerm_network_security_group.sealed
  override_during = plan
  values          = { id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/sealed" }
}

variables {
  allowed_cidr = "203.0.113.7/32"
}

run "the_network_is_a_subnet_with_its_exact_range_given_to_container_apps" {
  command = plan

  assert {
    condition     = tolist(azurerm_subnet.lab.address_prefixes) == tolist(["192.168.62.0/24"]) && azurerm_subnet.lab.delegation[0].service_delegation[0].name == "Microsoft.App/environments"
    error_message = "the lab network must be a subnet with the spec's range, 192.168.62.0/24, given to Container Apps"
  }
  assert {
    condition     = azurerm_container_app_environment.env.infrastructure_subnet_id == azurerm_subnet.lab.id && azurerm_container_app_environment.env.internal_load_balancer_enabled
    error_message = "the environment must be on the lab subnet, reached from the network only: nothing is published"
  }
}

run "each_machine_is_one_replica_reached_by_name_on_its_port" {
  command = plan

  assert {
    condition     = azurerm_container_app.store.template[0].min_replicas == 1 && azurerm_container_app.store.template[0].max_replicas == 1 && azurerm_container_app.app.template[0].min_replicas == 1 && azurerm_container_app.app.template[0].max_replicas == 1
    error_message = "each machine must be an app of one replica"
  }
  assert {
    condition     = azurerm_container_app.store.ingress[0].transport == "tcp" && azurerm_container_app.store.ingress[0].exposed_port == 6379 && !azurerm_container_app.store.ingress[0].external_enabled
    error_message = "store must be reached over TCP on 6379, inside the environment only"
  }
  assert {
    condition     = azurerm_container_app.app.ingress[0].transport == "http" && azurerm_container_app.app.ingress[0].target_port == 80 && !azurerm_container_app.app.ingress[0].external_enabled
    error_message = "app must be reached over HTTP on 80, inside the environment only"
  }
}

run "the_network_without_internet_is_sealed_at_its_subnet" {
  command = plan

  assert {
    condition     = azurerm_subnet_network_security_group_association.sealed.subnet_id == azurerm_subnet.lab.id
    error_message = "the seal must hold the lab subnet"
  }
  assert {
    condition     = sort([for r in azurerm_network_security_group.sealed.security_rule : "${r.direction} ${r.access} ${r.destination_address_prefix}" if r.direction == "Outbound"]) == sort(["Outbound Allow VirtualNetwork", "Outbound Allow MicrosoftContainerRegistry", "Outbound Allow AzureFrontDoor.FirstParty", "Outbound Deny Internet"])
    error_message = "the sealed subnet must go out to the network and Container Apps' own services alone"
  }
}

run "the_outputs_name_the_machines_and_how_to_run_the_checks" {
  command = plan

  assert {
    condition     = output.machines == { app = "app", store = "store" }
    error_message = "`machines` must give each machine's name in the environment"
  }
  assert {
    condition     = sort([for c in output.checks : "${c.position} ${c.service} ${c.container}"]) == sort(["app app isoloom-check", "store store isoloom-check"])
    error_message = "`checks` must name each position's runner: the check container in that machine's app"
  }
}
