terraform {
  required_version = ">= 1.5"
}

variable "interface_id" {
  type = string
}

resource "azurerm_linux_virtual_machine" "app" {
  name                  = "app"
  resource_group_name   = "app"
  location              = "westeurope"
  size                  = "Standard_F2"
  admin_username        = "app"
  network_interface_ids = [var.interface_id]

  os_disk {
    caching              = "ReadWrite"
    storage_account_type = "Standard_LRS"
  }
}
