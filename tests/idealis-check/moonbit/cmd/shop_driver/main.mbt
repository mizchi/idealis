// Implements fixtures/results/shop.ideal (plan 0105), whose behaviors
// return values (#395). The argument picks a wrong result: "offer" says
// every offer was bought, "equip" returns the item now held and "sell" the
// coins before the sale.

///|
struct Domain {
  mut gold : Int64
  owned : Set[@shop.Item]
  mut held : @shop.Item?
  fault : String
}

///|
fn price(item : @shop.Item) -> Int64 {
  match item {
    Bow => 1
    Sword => 2
  }
}

///|
impl @shop.Shop for Domain with fn state(self) {
  {
    gold: self.gold,
    owned: Set::from_iter(self.owned.iter()),
    held: self.held,
  }
}

///|
impl @shop.Shop for Domain with fn offer(self, item) {
  if self.owned.contains(item) {
    return None
  }
  let bought = self.gold >= price(item)
  if bought {
    self.gold -= price(item)
    self.owned.insert(item)
  }
  Some(bought || self.fault == "offer")
}

///|
impl @shop.Shop for Domain with fn equip(self, item) {
  if !self.owned.contains(item) {
    return None
  }
  let before = self.held
  self.held = Some(item)
  Some(if self.fault == "equip" { self.held } else { before })
}

///|
impl @shop.Shop for Domain with fn list(self) {
  let unsold : Set[@shop.Item] = Set([])
  for item in [@shop.Item::Bow, @shop.Item::Sword] {
    if !self.owned.contains(item) {
      unsold.insert(item)
    }
  }
  Some(unsold)
}

///|
impl @shop.Shop for Domain with fn sell(self, item) {
  if !self.owned.contains(item) || self.held == Some(item) {
    return None
  }
  let before = self.gold
  self.gold += price(item)
  self.owned.remove(item)
  Some({ item, price: if self.fault == "sell" { before } else { self.gold }, })
}

///|
impl @shop.Shop for Domain with fn drop(self) {
  guard self.held is Some(_) else { false }
  self.held = None
  true
}

///|
fn main {
  let fault = @io.argument()
  let server = @shop.Server(fn(_config) {
    { gold: 3, owned: Set([]), held: None, fault, }
  })
  while @io.read_line() is Some(line) {
    @io.write_line(server.handle(line))
  }
}
