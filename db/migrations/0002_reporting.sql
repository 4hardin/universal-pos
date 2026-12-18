-- Common reporting and lookup paths for sales, staff and transfer history.
CREATE INDEX sales_by_currency_date ON orders(currency,paid_at,paid_by,order_type)
    WHERE paid_at IS NOT NULL;
CREATE INDEX attendance_by_employee_date ON attendance(employee,clock_in);
CREATE INDEX transfers_by_target ON transfers(other_order,occurred) WHERE other_order IS NOT NULL;
CREATE INDEX items_by_arabic_name ON records(json_extract(data,'$.name.ar')) WHERE kind='item';
