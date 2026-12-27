# Two buildings of the region. The servers have addresses of their own, which
# costs less than a gateway, and accept nothing from outside; the database has
# no way out at all.

data "aws_availability_zones" "here" {
  state = "available"
}

locals {
  zones = slice(data.aws_availability_zones.here.names, 0, 2)
  range = "10.20.0.0/16"
}

resource "aws_vpc" "here" {
  cidr_block           = local.range
  enable_dns_support   = true
  enable_dns_hostnames = true
  tags                 = { Name = local.name }
}

# The network's own set of rules, which whatever names none would get, lets
# nothing through.
resource "aws_default_security_group" "nothing" {
  vpc_id = aws_vpc.here.id
}

resource "aws_internet_gateway" "here" {
  vpc_id = aws_vpc.here.id
  tags   = { Name = local.name }
}

resource "aws_subnet" "servers" {
  count             = 2
  vpc_id            = aws_vpc.here.id
  availability_zone = local.zones[count.index]
  cidr_block        = cidrsubnet(local.range, 8, count.index)
  tags              = { Name = "${local.name}-servers-${count.index + 1}" }
}

resource "aws_subnet" "database" {
  count             = 2
  vpc_id            = aws_vpc.here.id
  availability_zone = local.zones[count.index]
  cidr_block        = cidrsubnet(local.range, 8, 10 + count.index)
  tags              = { Name = "${local.name}-database-${count.index + 1}" }
}

resource "aws_route_table" "servers" {
  vpc_id = aws_vpc.here.id
  tags   = { Name = "${local.name}-servers" }

  route {
    cidr_block = "0.0.0.0/0"
    gateway_id = aws_internet_gateway.here.id
  }
}

resource "aws_route_table_association" "servers" {
  count          = 2
  subnet_id      = aws_subnet.servers[count.index].id
  route_table_id = aws_route_table.servers.id
}

resource "aws_route_table" "database" {
  vpc_id = aws_vpc.here.id
  tags   = { Name = "${local.name}-database" }

  # None, and one that somebody added goes with the next `apply`.
  route = []
}

resource "aws_route_table_association" "database" {
  count          = 2
  subnet_id      = aws_subnet.database[count.index].id
  route_table_id = aws_route_table.database.id
}

# Files go to storage inside AWS, which is free, and not over the internet.
resource "aws_vpc_endpoint" "storage" {
  vpc_id          = aws_vpc.here.id
  service_name    = "com.amazonaws.${var.region}.s3"
  route_table_ids = [aws_route_table.servers.id]
  tags            = { Name = "${local.name}-storage" }
}

# Who may talk to whom. Nothing else is open: no SSH, no way from the web
# server to the worker, and none back (D-189).

resource "aws_security_group" "balancer" {
  name        = "${local.name}-balancer"
  description = "The load balancer"
  vpc_id      = aws_vpc.here.id
}

resource "aws_security_group" "web" {
  name        = "${local.name}-web"
  description = "The web servers"
  vpc_id      = aws_vpc.here.id
}

resource "aws_security_group" "worker" {
  name        = "${local.name}-worker"
  description = "The processing server"
  vpc_id      = aws_vpc.here.id
}

resource "aws_security_group" "database" {
  name        = "${local.name}-database"
  description = "The database"
  vpc_id      = aws_vpc.here.id
}

resource "aws_vpc_security_group_ingress_rule" "people" {
  for_each          = toset(["80", "443"])
  security_group_id = aws_security_group.balancer.id
  description       = "People's browsers"
  cidr_ipv4         = "0.0.0.0/0"
  ip_protocol       = "tcp"
  from_port         = tonumber(each.value)
  to_port           = tonumber(each.value)
}

resource "aws_vpc_security_group_egress_rule" "balancer_to_web" {
  security_group_id            = aws_security_group.balancer.id
  description                  = "Requests"
  referenced_security_group_id = aws_security_group.web.id
  ip_protocol                  = "tcp"
  from_port                    = 8000
  to_port                      = 8000
}

resource "aws_vpc_security_group_ingress_rule" "web_from_balancer" {
  security_group_id            = aws_security_group.web.id
  description                  = "Requests"
  referenced_security_group_id = aws_security_group.balancer.id
  ip_protocol                  = "tcp"
  from_port                    = 8000
  to_port                      = 8000
}

locals {
  servers = { web = aws_security_group.web.id, worker = aws_security_group.worker.id }
}

resource "aws_vpc_security_group_egress_rule" "to_database" {
  for_each                     = local.servers
  security_group_id            = each.value
  description                  = "Queries"
  referenced_security_group_id = aws_security_group.database.id
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
}

resource "aws_vpc_security_group_ingress_rule" "database_from" {
  for_each                     = local.servers
  security_group_id            = aws_security_group.database.id
  description                  = "Queries of ${each.key}"
  referenced_security_group_id = each.value
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
}

# Storage, email, the virus scanner's signatures and the system's updates,
# which Ubuntu gives over port 80 and signs. A container that opens a file has
# no network at all (D-190).
resource "aws_vpc_security_group_egress_rule" "outside" {
  for_each = {
    for pair in setproduct(keys(local.servers), [80, 443]) : "${pair[0]}-${pair[1]}" => {
      group = local.servers[pair[0]], port = pair[1]
    }
  }
  security_group_id = each.value.group
  description       = "Storage, updates and AWS"
  cidr_ipv4         = "0.0.0.0/0"
  ip_protocol       = "tcp"
  from_port         = each.value.port
  to_port           = each.value.port
}
