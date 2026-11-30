package parser

import (
	"strings"

	"example.com/fixture/util"
)

// Greeter greets.
type Greeter interface {
	Greet() string
}

// Parser splits text into words.
type Parser struct {
	src string
}

// Pair is two numbers.
type Pair = [2]int

// Default is an empty parser.
var Default = New("")

// New makes a parser over src.
func New(src string) *Parser {
	return &Parser{src: src}
}

// Parse splits into tokens.
func (p *Parser) Parse() []string {
	limit := util.Helper()
	words := strings.Split(p.src, " ")
	out := []string{strings.Join(words, "")}
	for i := 0; i < limit && i < len(words); i++ {
		out = append(out, p.nextToken(words[i]))
	}
	return out
}

func (p *Parser) nextToken(w string) string {
	return w
}

// Greet says hello.
func (p Parser) Greet() string {
	return "hi " + p.src
}
