// Builder: chainable `Where`/`Limit` returning the builder, finished by
// `SQL`, started by `From`.
package query

type Query struct {
	table string
	limit int
}

func From(table string) *Query { return &Query{table: table} }

func (q *Query) Where(cond string) *Query { return q }

func (q *Query) Limit(n int) *Query {
	q.limit = n
	return q
}

func (q *Query) SQL() string { return q.table }
