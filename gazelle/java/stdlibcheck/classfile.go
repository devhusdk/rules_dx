package stdlibcheck

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"io"
)

const (
	classMagic = 0xCAFEBABE
	accPublic  = 0x0001

	constUtf8   = 1
	constLong   = 5
	constDouble = 6
)

var constantSizes = map[uint8]int64{
	3: 4, 4: 4, constLong: 8, constDouble: 8, 7: 2, 8: 2, 9: 4, 10: 4, 11: 4, 12: 4, 15: 3, 16: 2, 17: 4, 18: 4, 19: 2, 20: 2,
}

type classReader struct {
	r   *bytes.Reader
	err error
}

func (c *classReader) read(into any) {
	if c.err == nil {
		c.err = binary.Read(c.r, binary.BigEndian, into)
	}
}

func (c *classReader) u1() (v uint8)  { c.read(&v); return v }
func (c *classReader) u2() (v uint16) { c.read(&v); return v }
func (c *classReader) u4() (v uint32) { c.read(&v); return v }

func (c *classReader) take(n int64) []byte {
	if c.err != nil {
		return nil
	}
	if n > int64(c.r.Len()) {
		c.err = io.ErrUnexpectedEOF
		return nil
	}
	data := make([]byte, n)
	c.read(data)
	return data
}

func (c *classReader) members(visit func(access, name uint16)) {
	for range c.u2() {
		access, name := c.u2(), c.u2()
		c.u2()
		for range c.u2() {
			c.u2()
			c.take(int64(c.u4()))
		}
		if c.err != nil {
			return
		}
		visit(access, name)
	}
}

func methodNames(class []byte) ([]string, error) {
	c := &classReader{r: bytes.NewReader(class)}
	if magic := c.u4(); c.err == nil && magic != classMagic {
		return nil, fmt.Errorf("magic %#x is not a class file", magic)
	}
	c.take(4)
	texts := make(map[uint16]string)
	count := c.u2()
	for i := uint16(1); i < count && c.err == nil; i++ {
		tag := c.u1()
		if tag == constUtf8 {
			texts[i] = string(c.take(int64(c.u2())))
			continue
		}
		size, known := constantSizes[tag]
		if !known && c.err == nil {
			return nil, fmt.Errorf("unknown constant tag %d", tag)
		}
		c.take(size)
		if tag == constLong || tag == constDouble {
			i++
		}
	}
	c.take(6)
	c.take(2 * int64(c.u2()))
	c.members(func(uint16, uint16) {})
	var names []string
	c.members(func(access, name uint16) {
		if access&accPublic != 0 {
			names = append(names, texts[name])
		}
	})
	return names, c.err
}
