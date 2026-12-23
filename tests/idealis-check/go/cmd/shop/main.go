// Command shop implements fixtures/results/shop.ideal (plan 0104), whose
// behaviors return values (#395). The first argument picks a wrong result:
// "offer" says every offer was bought, "equip" returns the item now held
// and "sell" the coins before the sale.
package main

import (
	"fmt"
	"os"

	"github.com/mizchi/idealis/tests/idealis-check/go/shop"
)

type domain struct {
	gold  uint64
	owned shop.Set[shop.Item]
	held  *shop.Item
	fault string
}

func price(item shop.Item) uint64 {
	if item == shop.ItemBow {
		return 1
	}
	return 2
}

func (d *domain) State() shop.State {
	return shop.State{Gold: d.gold, Owned: d.owned, Held: d.held}
}

func (d *domain) Offer(item shop.Item) (bool, bool) {
	if _, ok := d.owned[item]; ok {
		return false, false
	}
	bought := d.gold >= price(item)
	if bought {
		d.gold -= price(item)
		d.owned[item] = struct{}{}
	}
	return bought || d.fault == "offer", true
}

func (d *domain) Equip(item shop.Item) (*shop.Item, bool) {
	if _, ok := d.owned[item]; !ok {
		return nil, false
	}
	before := d.held
	d.held = &item
	if d.fault == "equip" {
		return d.held, true
	}
	return before, true
}

func (d *domain) List() (shop.Set[shop.Item], bool) {
	unsold := shop.Set[shop.Item]{}
	for _, item := range []shop.Item{shop.ItemBow, shop.ItemSword} {
		if _, ok := d.owned[item]; !ok {
			unsold[item] = struct{}{}
		}
	}
	return unsold, true
}

func (d *domain) Sell(item shop.Item) (shop.Offer, bool) {
	if _, ok := d.owned[item]; !ok || d.held != nil && *d.held == item {
		return shop.Offer{}, false
	}
	before := d.gold
	d.gold += price(item)
	delete(d.owned, item)
	if d.fault == "sell" {
		return shop.Offer{Item: item, Price: before}, true
	}
	return shop.Offer{Item: item, Price: d.gold}, true
}

func (d *domain) Drop() bool {
	if d.held == nil {
		return false
	}
	d.held = nil
	return true
}

func main() {
	fault := ""
	if len(os.Args) > 1 {
		fault = os.Args[1]
	}
	create := func(shop.Config) shop.Shop {
		return &domain{gold: 3, owned: shop.Set[shop.Item]{}, fault: fault}
	}
	if err := shop.Serve(create, os.Stdin, os.Stdout); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
