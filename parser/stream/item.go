package stream

import "math"

// Item is what makes two weapons of the same type look different.
type Item struct {
	Def   int     // item definition: tells knives and gloves apart
	Kit   int     // paint kit, 0 = none
	Seed  int     // pattern placement
	Wear  float32 // 0 = factory new, 1 = worn out
	Model string  // hash of the model path as text (CS2 only)
	Mesh  uint64  // mesh groups to show (CS2 only)

	StatTrak int // kills on the counter plus one, 0 = no counter
	Stickers [6]Sticker
	Charm    Charm
}

type Sticker struct {
	ID, Slot       int // sticker kit, and the place on the weapon it was put relative to
	Wear, Scale    float32
	Rotation, X, Y float32
}

type Charm struct {
	ID      int
	X, Y, Z float32 // inches from the weapon's own bone
}

// Attribute numbers shared by both games.
const (
	attrKit  = 6
	attrSeed = 7
	attrWear = 8

	attrStatTrak      = 80
	attrSticker       = 113 // four per sticker: kit, wear, scale, rotation
	attrStickerOffset = 278 // two per sticker
	attrStickerSlot   = 290
	attrCharm         = 299 // kit and three offsets
)

const stickers = 6

const ()

// Set stores one networked attribute.
func (i *Item) Set(attribute int, value float32) {
	switch attribute {
	case attrKit:
		i.Kit = int(value + 0.5)
	case attrSeed:
		i.Seed = int(value)
	case attrWear:
		i.Wear = value
	}
	// Whole numbers travel as the bits of a float.
	whole := int(math.Float32bits(value))
	switch a := attribute; {
	case a == attrStatTrak:
		i.StatTrak = whole + 1
	case a >= attrSticker && a < attrSticker+4*stickers:
		s := &i.Stickers[(a-attrSticker)/4]
		switch (a - attrSticker) % 4 {
		case 0:
			s.ID = whole
		case 1:
			s.Wear = value
		case 2:
			s.Scale = value
		case 3:
			s.Rotation = value
		}
	case a >= attrStickerOffset && a < attrStickerOffset+2*stickers:
		s := &i.Stickers[(a-attrStickerOffset)/2]
		if (a-attrStickerOffset)%2 == 0 {
			s.X = value
		} else {
			s.Y = value
		}
	case a >= attrStickerSlot && a < attrStickerSlot+stickers:
		i.Stickers[a-attrStickerSlot].Slot = whole + 1
	case a == attrCharm:
		i.Charm.ID = whole
	case a == attrCharm+1:
		i.Charm.X = value
	case a == attrCharm+2:
		i.Charm.Y = value
	case a == attrCharm+3:
		i.Charm.Z = value
	}
}

// Fields returns the item for an event. Seed and wear only matter on painted items.
func (i Item) Fields() map[string]any {
	f := map[string]any{"def": i.Def}
	if i.Kit > 0 {
		f["kit"], f["seed"], f["wear"] = i.Kit, i.Seed, i.Wear
	}
	if i.Model != "" {
		f["model"] = i.Model
	}
	if i.Mesh != 0 && i.Mesh != ^uint64(0) {
		f["mesh"] = i.Mesh & 0xffffffff
	}
	if i.StatTrak > 0 {
		f["st"] = i.StatTrak - 1
	}
	var list [][]float32
	for n, s := range i.Stickers {
		if s.ID == 0 {
			continue
		}
		slot, scale := s.Slot-1, s.Scale
		if slot < 0 {
			slot = n
		}
		if scale == 0 {
			scale = 1
		}
		list = append(list, []float32{float32(s.ID), float32(slot), s.Wear, scale, s.Rotation, s.X, s.Y})
	}
	if list != nil {
		f["stickers"] = list
	}
	if c := i.Charm; c.ID > 0 {
		f["charm"] = []float32{float32(c.ID), c.X, c.Y, c.Z}
	}
	return f
}
