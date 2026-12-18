-- SQLite is the sole source of truth. Amounts are signed 64-bit minor units.
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL CHECK(json_valid(value))
) STRICT;

CREATE TABLE roles (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
    permissions TEXT NOT NULL CHECK(json_valid(permissions)),
    owner INTEGER NOT NULL DEFAULT 0 CHECK(owner IN (0,1))
) STRICT;

CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE UNIQUE,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    pin_hash TEXT,
    role_id INTEGER NOT NULL REFERENCES roles(id),
    language TEXT NOT NULL,
    theme TEXT NOT NULL DEFAULT 'system' CHECK(theme IN ('system','light','dark')),
    limits TEXT NOT NULL CHECK(json_valid(limits)),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    failures INTEGER NOT NULL DEFAULT 0,
    locked_until INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE audit (
    id INTEGER PRIMARY KEY,
    occurred INTEGER NOT NULL DEFAULT (unixepoch()),
    actor INTEGER REFERENCES users(id),
    action TEXT NOT NULL,
    subject TEXT NOT NULL,
    old_value TEXT CHECK(old_value IS NULL OR json_valid(old_value)),
    new_value TEXT CHECK(new_value IS NULL OR json_valid(new_value))
) STRICT;
CREATE INDEX audit_history ON audit(occurred DESC, id DESC);

-- Typed catalog records are validated in Rust. Revisions catch edits from a stale window.
CREATE TABLE records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK(kind IN
        ('currency','category','item','tax','discount','method','area','table','order_type','employee')),
    data TEXT NOT NULL CHECK(json_valid(data)),
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX records_by_kind ON records(kind, id);
CREATE UNIQUE INDEX currencies_by_code ON records(json_extract(data,'$.code')) WHERE kind='currency';
CREATE UNIQUE INDEX items_by_sku ON records(json_extract(data,'$.sku') COLLATE NOCASE)
    WHERE kind='item' AND json_extract(data,'$.sku') <> '';
CREATE UNIQUE INDEX items_by_barcode ON records(json_extract(data,'$.barcode') COLLATE NOCASE)
    WHERE kind='item' AND json_extract(data,'$.barcode') <> '';
CREATE INDEX items_by_category ON records(json_extract(data,'$.category'), id) WHERE kind='item';
CREATE INDEX items_by_name ON records(json_extract(data,'$.name.en') COLLATE NOCASE) WHERE kind='item';
CREATE TABLE rates (
    id INTEGER PRIMARY KEY,
    currency INTEGER NOT NULL REFERENCES records(id) ON DELETE CASCADE,
    occurred INTEGER NOT NULL DEFAULT (unixepoch()),
    rate INTEGER NOT NULL CHECK(rate > 0),
    actor INTEGER NOT NULL REFERENCES users(id)
) STRICT;
CREATE INDEX rate_history ON rates(currency, occurred DESC, id DESC);

CREATE TABLE orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token TEXT NOT NULL UNIQUE,
    revision INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL CHECK(status IN ('open','held','paid','void','refunded','merged')),
    order_type INTEGER NOT NULL REFERENCES records(id),
    table_id INTEGER REFERENCES records(id),
    number INTEGER,
    customer TEXT NOT NULL DEFAULT '',
    currency INTEGER NOT NULL REFERENCES records(id),
    currency_snapshot TEXT NOT NULL CHECK(json_valid(currency_snapshot)),
    discount TEXT NOT NULL CHECK(json_valid(discount)),
    subtotal INTEGER NOT NULL,
    discounts INTEGER NOT NULL,
    tax INTEGER NOT NULL,
    total INTEGER NOT NULL CHECK(total >= 0),
    refunded INTEGER NOT NULL DEFAULT 0 CHECK(refunded >= 0 AND refunded <= total),
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    paid_by INTEGER REFERENCES users(id),
    paid_at INTEGER
) STRICT;
CREATE UNIQUE INDEX one_open_order_per_table ON orders(table_id)
    WHERE table_id IS NOT NULL AND status IN ('open','held');
CREATE INDEX orders_by_status ON orders(status, id DESC);
CREATE INDEX orders_by_table ON orders(table_id, status);
CREATE INDEX orders_by_date ON orders(paid_at, paid_by, order_type);
CREATE UNIQUE INDEX takeaway_sequence ON orders(number) WHERE number IS NOT NULL;
CREATE TABLE order_lines (
    order_id INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    item_id INTEGER NOT NULL REFERENCES records(id),
    category INTEGER,
    quantity INTEGER NOT NULL CHECK(quantity > 0),
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    line_total INTEGER NOT NULL,
    PRIMARY KEY(order_id, position)
) STRICT;
CREATE INDEX lines_by_item ON order_lines(item_id, order_id);
CREATE INDEX lines_by_category ON order_lines(category, order_id);

CREATE TABLE payments (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    method INTEGER NOT NULL REFERENCES records(id),
    amount INTEGER NOT NULL,
    tendered INTEGER NOT NULL,
    share TEXT NOT NULL DEFAULT '',
    actor INTEGER NOT NULL REFERENCES users(id),
    occurred INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX payments_by_order ON payments(order_id);
CREATE INDEX payments_by_actor ON payments(actor, occurred);
CREATE TABLE adjustments (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    kind TEXT NOT NULL CHECK(kind IN ('void','refund')),
    amount INTEGER NOT NULL,
    reason TEXT NOT NULL,
    actor INTEGER NOT NULL REFERENCES users(id),
    occurred INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX adjustments_by_actor ON adjustments(actor, occurred, kind);
CREATE TABLE transfers (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    other_order INTEGER REFERENCES orders(id),
    action TEXT NOT NULL,
    from_type INTEGER NOT NULL REFERENCES records(id),
    to_type INTEGER NOT NULL REFERENCES records(id),
    from_table INTEGER,
    to_table INTEGER,
    actor INTEGER NOT NULL REFERENCES users(id),
    occurred INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX transfers_by_order ON transfers(order_id, occurred);

CREATE TABLE salaries (
    id INTEGER PRIMARY KEY,
    employee INTEGER NOT NULL REFERENCES records(id),
    effective TEXT NOT NULL,
    amount INTEGER NOT NULL CHECK(amount >= 0),
    frequency TEXT NOT NULL CHECK(frequency IN ('hourly','daily','monthly')),
    UNIQUE(employee, effective)
) STRICT;
CREATE TABLE shifts (
    id INTEGER PRIMARY KEY,
    employee INTEGER NOT NULL REFERENCES records(id),
    day TEXT NOT NULL,
    start INTEGER NOT NULL,
    finish INTEGER NOT NULL CHECK(finish > start),
    UNIQUE(employee, day)
) STRICT;
CREATE TABLE attendance (
    id INTEGER PRIMARY KEY,
    employee INTEGER NOT NULL REFERENCES records(id),
    clock_in INTEGER NOT NULL,
    clock_out INTEGER CHECK(clock_out IS NULL OR clock_out > clock_in),
    reason TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE UNIQUE INDEX one_active_clock ON attendance(employee) WHERE clock_out IS NULL;
CREATE INDEX attendance_by_date ON attendance(clock_in, employee);
CREATE TABLE rewards (
    id INTEGER PRIMARY KEY,
    employee INTEGER NOT NULL REFERENCES records(id),
    day TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('bonus','commission','deduction','note')),
    amount INTEGER NOT NULL CHECK(amount >= 0),
    reason TEXT NOT NULL
) STRICT;
CREATE INDEX rewards_by_employee ON rewards(employee, day);
