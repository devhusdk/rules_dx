SELECT payments.id
FROM (SELECT id FROM refunds) AS payments
LEFT JOIN extra ON extra.id = payments.id
