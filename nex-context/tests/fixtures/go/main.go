package main

import (
	"fmt"

	"example.com/fixture/parser"
	u "example.com/fixture/util"
)

// Run parses and counts.
func Run(src string) int {
	p := parser.New(src)
	fmt.Println(u.MaxDepth)
	return len(p.Parse()) + u.Helper()
}

func main() {
	Run("a b")
}
